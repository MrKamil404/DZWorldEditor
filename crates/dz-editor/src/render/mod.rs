//! Hardware-accelerated WGPU renderer for DayZ terrain, models, water, sky, shadows, and post-processing.
mod mipmap;
mod ripples;
mod shaders;
mod types;

use crate::camera::box_outside;
use dz_core::terrain::{Heightmap, Rect};
use eframe::egui;
use eframe::egui_wgpu;
use eframe::wgpu;
use mipmap::{mip_level_count, MipmapGenerator};
use shaders::{
    impostor_wgsl, mesh_wgsl, outside_wgsl, road_project_wgsl, shadow_wgsl, terrain_shadow_wgsl,
    terrain_wgsl, water_wgsl, AoUniforms, BloomUniforms, ExposureUniforms, GodRaysUniforms,
    ImpostorUniforms, MatUniforms, MeshDrawUniforms, MeshFrameUniforms, OutsideUniforms,
    PostUniforms, SkyUniforms, TerrainShadowUniforms, TerrainUniforms, WaterUniforms, AO_WGSL,
    BLOOM_DOWN_WGSL, BLOOM_PRE_WGSL, BLOOM_UP_WGSL, EXPOSURE_ADAPT_WGSL, GODRAYS_WGSL,
    LUM_DOWN_WGSL, POST_WGSL, SKY_WGSL,
};
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::{Arc, Mutex};
use types::{
    ao_look, eye_relative_wgpu, gl_to_wgpu_z, MapConfigTexturesUpload, Upload,
    PASS_BLEND, PASS_DECAL, PASS_OPAQUE, PASS_WATER, PLAIN_FOG,
};

pub use types::{
    BrushView, Frame, IMPOSTOR_LAYERS, IMPOSTOR_SIZE, LightGpu, MapConfigGpu, MemoryStats, MeshData,
    ModelMap, ModelPreviewFrame, ObjectDraw, PATCH, PreviewCylinder, RenderSnapshot,
    ShadowCascades, Shading, SkyFrame, SkyPicture, Stats, TerrainLod,
};

/// Render target format stored in `egui_wgpu::CallbackResources` by `main.rs`.
pub struct TargetFormat(pub wgpu::TextureFormat);

struct Tex2d {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    mips: u32,
}

impl Tex2d {
    fn from_rgba8(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mipgen: &MipmapGenerator,
        encoder: &mut wgpu::CommandEncoder,
        label: &str,
        w: u32,
        h: u32,
        rgba: &[u8],
        mipmapped: bool,
    ) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        let mips = if mipmapped { mip_level_count(w, h) } else { 1 };
        let usage = if mips > 1 {
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT
        } else {
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        });
        if rgba.len() >= (w * h * 4) as usize {
            queue.write_texture(
                tex.as_image_copy(),
                &rgba[..(w * h * 4) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            if mips > 1 {
                mipgen.generate_2d(device, encoder, &tex, mips);
            }
        }
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Self { tex, view, mips }
    }

    fn empty(
        device: &wgpu::Device,
        label: &str,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
        mips: u32,
        layers: u32,
    ) -> Self {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: layers.max(1) },
            mip_level_count: mips.max(1),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(if layers > 1 {
                wgpu::TextureViewDimension::D2Array
            } else {
                wgpu::TextureViewDimension::D2
            }),
            ..Default::default()
        });
        Self { tex, view, mips: mips.max(1) }
    }
}

fn rgb_to_rgba(rgb: &[u8]) -> Vec<u8> {
    use rayon::prelude::*;
    let px = rgb.len() / 3;
    let mut out = vec![255u8; px * 4];
    if px >= 262_144 {
        out.par_chunks_mut(4096 * 4)
            .zip(rgb.par_chunks(4096 * 3))
            .for_each(|(dst, src)| {
                for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(3)) {
                    d[0] = s[0];
                    d[1] = s[1];
                    d[2] = s[2];
                }
            });
    } else {
        for (d, s) in out.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
            d[0] = s[0];
            d[1] = s[1];
            d[2] = s[2];
        }
    }
    out
}

/// Prepares the mask buffer for GPU upload; safe to call on a background thread.
pub fn prepare_mask_upload(m: &dz_core::terrain::MaskMap) -> (i32, i32, Vec<u8>) {
    let f = m.width.max(m.height).div_ceil(16384).max(1);
    let (w, h) = (m.width / f, m.height / f);
    let data = if f == 1 {
        m.data.clone()
    } else {
        use rayon::prelude::*;
        let mut d = vec![0u8; w * h];
        d.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let sy = y * f;
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = m.at(x * f, sy);
            }
        });
        d
    };
    (w as i32, h as i32, data)
}

/// Downscales the satellite image (if > 4096) and expands RGB to RGBA for GPU upload;
/// safe to call on a background thread.
pub fn prepare_satellite_rgba(s: &dz_core::terrain::RgbImage) -> (i32, i32, Vec<u8>) {
    if s.width.max(s.height) > 4096 {
        let img = s.resized(4096, 4096);
        (img.width as i32, img.height as i32, rgb_to_rgba(&img.data))
    } else {
        (s.width as i32, s.height as i32, rgb_to_rgba(&s.data))
    }
}

fn grow_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<wgpu::Buffer>,
    label: &str,
    usage: wgpu::BufferUsages,
    data: &[u8],
    min_bytes: usize,
) -> bool {
    let needed = data.len().max(min_bytes).next_multiple_of(4);
    let recreate = slot.as_ref().is_none_or(|b| b.size() < needed as u64);
    if recreate {
        let cap = needed.next_power_of_two().max(min_bytes).max(64);
        *slot = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: cap as u64,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    if !data.is_empty() {
        if let Some(buf) = slot.as_ref() {
            queue.write_buffer(buf, 0, data);
        }
    }
    recreate
}

struct MatGpu {
    mode: i32,
    blend: forest_core::model3d::Blend,
    bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
    _uniform_buf: wgpu::Buffer,
}

struct Model {
    vbo: wgpu::Buffer,
    ebo: wgpu::Buffer,
    /// `(first_index, index_count, has_base_tex, default_mat_bg, default_shadow_bg, mat)`
    batches: Vec<(u32, u32, bool, wgpu::BindGroup, wgpu::BindGroup, Option<MatGpu>)>,
    batch_pass: Vec<u8>,
    /// Closed vertical triangular prisms for C1 terrain-depth projection (`conform` roads/decals).
    prism_vbo: Option<wgpu::Buffer>,
    prism_ebo: Option<wgpu::Buffer>,
    /// `(first_index, index_count)` in `prism_ebo`, aligned 1:1 with `batches`.
    prism_batches: Vec<(u32, u32)>,
    passes: u8,
    triangles: u32,
    conform: bool,
    decal: bool,
    road: bool,
    decal_lift: f32,
    water: bool,
    water_look: dz_core::ponds::WaterLook,
    textures: Vec<String>,
    bytes: usize,
    used: f32,
}

struct Target {
    _color: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    terrain_depth: wgpu::Texture,
    terrain_depth_view: wgpu::TextureView,
    size: [u32; 2],
}

struct OcclusionTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: [u32; 2],
}

struct BloomChain {
    mips: [Tex2d; 5],
    src_size: [u32; 2],
    vp_size: [u32; 2],
    _pre_u: wgpu::Buffer,
    _down_u: [wgpu::Buffer; 4],
    _up_u: [wgpu::Buffer; 4],
    pre_bg: wgpu::BindGroup,
    down_bgs: [wgpu::BindGroup; 4],
    up_bgs: [wgpu::BindGroup; 4],
}

struct GodRaysTarget {
    tex: Tex2d,
    size: [u32; 2],
    depth_size: [u32; 2],
    bg: wgpu::BindGroup,
}

struct ViewGpu {
    target: Option<Target>,
    occlusion: Option<OcclusionTarget>,
    bloom: Option<BloomChain>,
    godrays: Option<GodRaysTarget>,
    lum16: Tex2d,
    exp_ping: [Tex2d; 2],
    exp_flip: usize,
    exp_inited: bool,
    patch_instances: Option<wgpu::Buffer>,
    mesh_instances: Option<wgpu::Buffer>,
    instances_uploaded: Option<usize>,
    preview_instances: Option<wgpu::Buffer>,
    box_instances: Option<wgpu::Buffer>,
    impostor_instances: Option<wgpu::Buffer>,
    shadow_instances: [Option<wgpu::Buffer>; 3],
    shadow_uploaded: [Option<usize>; 3],
    terrain_u: wgpu::Buffer,
    terrain_shadow_u: [wgpu::Buffer; 3],
    outside_u: wgpu::Buffer,
    water_u: wgpu::Buffer,
    mesh_frame_u: wgpu::Buffer,
    shadow_frame_u: [wgpu::Buffer; 3],
    impostor_u: wgpu::Buffer,
    sky_u: wgpu::Buffer,
    ao_u: wgpu::Buffer,
    godrays_u: wgpu::Buffer,
    exposure_u: wgpu::Buffer,
    post_u: wgpu::Buffer,
    draw_u_buf: Option<wgpu::Buffer>,
    draw_u_bg: Option<wgpu::BindGroup>,
    draw_u_key: Option<usize>,
    draw_u_slots: Vec<[u32; 4]>,
    terrain_frame_bg: Option<wgpu::BindGroup>,
    terrain_shadow_bgs: [wgpu::BindGroup; 3],
    outside_frame_bg: Option<wgpu::BindGroup>,
    water_frame_bg: Option<wgpu::BindGroup>,
    mesh_frame_bg: Option<wgpu::BindGroup>,
    shadow_frame_bgs: [wgpu::BindGroup; 3],
    road_tex_bg: Option<wgpu::BindGroup>,
    road_tex_key: ([u32; 2], u64),
    impostor_bg: Option<wgpu::BindGroup>,
    sky_bg: Option<wgpu::BindGroup>,
    /// The sky pictures `sky_bg` was made with.
    sky_shown: Option<Arc<[String; 7]>>,
    ao_bg: Option<wgpu::BindGroup>,
    ao_bg_depth_size: [u32; 2],
    lum_bg: Option<wgpu::BindGroup>,
    lum_bg_size: [u32; 2],
    adapt_bgs: [wgpu::BindGroup; 2],
    post_bgs: [Option<wgpu::BindGroup>; 2],
    post_bg_key: ([u32; 2], Option<[u32; 2]>, bool, bool),
}

impl ViewGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, layouts: &Layouts, samplers: &Samplers) -> Self {
        let make_u = |label, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let terrain_u = make_u("terrain_u", std::mem::size_of::<TerrainUniforms>());
        let terrain_shadow_u: [wgpu::Buffer; 3] = std::array::from_fn(|i| {
            make_u(
                match i { 0 => "terrain_shadow_u0", 1 => "terrain_shadow_u1", _ => "terrain_shadow_u2" },
                std::mem::size_of::<TerrainShadowUniforms>(),
            )
        });
        let outside_u = make_u("outside_u", std::mem::size_of::<OutsideUniforms>());
        let water_u = make_u("water_u", std::mem::size_of::<WaterUniforms>());
        let mesh_frame_u = make_u("mesh_frame_u", std::mem::size_of::<MeshFrameUniforms>());
        let shadow_frame_u: [wgpu::Buffer; 3] = std::array::from_fn(|i| {
            make_u(
                match i { 0 => "shadow_frame_u0", 1 => "shadow_frame_u1", _ => "shadow_frame_u2" },
                std::mem::size_of::<MeshFrameUniforms>(),
            )
        });
        let impostor_u = make_u("impostor_u", std::mem::size_of::<ImpostorUniforms>());
        let sky_u = make_u("sky_u", std::mem::size_of::<SkyUniforms>());
        let ao_u = make_u("ao_u", std::mem::size_of::<AoUniforms>());
        let godrays_u = make_u("godrays_u", std::mem::size_of::<GodRaysUniforms>());
        let exposure_u = make_u("exposure_u", std::mem::size_of::<ExposureUniforms>());
        let post_u = make_u("post_u", std::mem::size_of::<PostUniforms>());

        let terrain_shadow_bgs: [wgpu::BindGroup; 3] = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("terrain_shadow_bg"),
                layout: &layouts.terrain_shadow_frame,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: terrain_shadow_u[i].as_entire_binding(),
                }],
            })
        });
        let shadow_frame_bgs: [wgpu::BindGroup; 3] = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow_frame_bg"),
                layout: &layouts.shadow_frame,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: shadow_frame_u[i].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.mesh_tex) },
                ],
            })
        });

        let lum16 = Tex2d::empty(
            device,
            "lum16",
            16,
            16,
            wgpu::TextureFormat::R16Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            1,
            1,
        );
        let one_f16: u16 = 0x3C00; // 1.0 in IEEE 754 binary16
        let exp_ping: [Tex2d; 2] = std::array::from_fn(|i| {
            let t = Tex2d::empty(
                device,
                if i == 0 { "exp_ping0" } else { "exp_ping1" },
                1,
                1,
                wgpu::TextureFormat::R16Float,
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST,
                1,
                1,
            );
            queue.write_texture(
                t.tex.as_image_copy(),
                bytemuck::bytes_of(&one_f16),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2), rows_per_image: Some(1) },
                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            );
            t
        });
        let adapt_bgs: [wgpu::BindGroup; 2] = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("adapt_bg"),
                layout: &layouts.exposure_adapt,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: exposure_u.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&lum16.view) },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&exp_ping[1 - i].view),
                    },
                ],
            })
        });

        Self {
            target: None,
            occlusion: None,
            bloom: None,
            godrays: None,
            lum16,
            exp_ping,
            exp_flip: 0,
            exp_inited: false,
            patch_instances: None,
            mesh_instances: None,
            instances_uploaded: None,
            preview_instances: None,
            box_instances: None,
            impostor_instances: None,
            shadow_instances: [None, None, None],
            shadow_uploaded: [None, None, None],
            terrain_u,
            terrain_shadow_u,
            outside_u,
            water_u,
            mesh_frame_u,
            shadow_frame_u,
            impostor_u,
            sky_u,
            ao_u,
            godrays_u,
            exposure_u,
            post_u,
            draw_u_buf: None,
            draw_u_bg: None,
            draw_u_key: None,
            draw_u_slots: Vec::new(),
            terrain_frame_bg: None,
            terrain_shadow_bgs,
            outside_frame_bg: None,
            water_frame_bg: None,
            mesh_frame_bg: None,
            shadow_frame_bgs,
            road_tex_bg: None,
            road_tex_key: ([0, 0], 0),
            impostor_bg: None,
            sky_bg: None,
            sky_shown: None,
            ao_bg: None,
            ao_bg_depth_size: [0, 0],
            lum_bg: None,
            lum_bg_size: [0, 0],
            adapt_bgs,
            post_bgs: [None, None],
            post_bg_key: ([0, 0], None, false, false),
        }
    }

    fn invalidate_sampler_bgs(&mut self, device: &wgpu::Device, layouts: &Layouts, samplers: &Samplers) {
        self.terrain_frame_bg = None;
        self.outside_frame_bg = None;
        self.water_frame_bg = None;
        self.mesh_frame_bg = None;
        self.impostor_bg = None;
        self.sky_bg = None;
        self.bloom = None;
        self.lum_bg = None;
        self.post_bgs = [None, None];
        self.shadow_frame_bgs = std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow_frame_bg"),
                layout: &layouts.shadow_frame,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.shadow_frame_u[i].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.mesh_tex) },
                ],
            })
        });
    }
}

struct Layouts {
    terrain_frame: wgpu::BindGroupLayout,
    terrain_tex: wgpu::BindGroupLayout,
    terrain_shadow_frame: wgpu::BindGroupLayout,
    terrain_shadow_tex: wgpu::BindGroupLayout,
    outside_frame: wgpu::BindGroupLayout,
    outside_tex: wgpu::BindGroupLayout,
    water_frame: wgpu::BindGroupLayout,
    water_tex: wgpu::BindGroupLayout,
    mesh_frame: wgpu::BindGroupLayout,
    mesh_tex: wgpu::BindGroupLayout,
    road_tex: wgpu::BindGroupLayout,
    mesh_draw: wgpu::BindGroupLayout,
    mesh_mat: wgpu::BindGroupLayout,
    shadow_frame: wgpu::BindGroupLayout,
    shadow_mat: wgpu::BindGroupLayout,
    impostor: wgpu::BindGroupLayout,
    sky: wgpu::BindGroupLayout,
    ao: wgpu::BindGroupLayout,
    bloom: wgpu::BindGroupLayout,
    godrays: wgpu::BindGroupLayout,
    lum_down: wgpu::BindGroupLayout,
    exposure_adapt: wgpu::BindGroupLayout,
    post: wgpu::BindGroupLayout,
}

struct Pipelines {
    terrain_fill: wgpu::RenderPipeline,
    terrain_wire: wgpu::RenderPipeline,
    terrain_shadow: wgpu::RenderPipeline,
    outside_fill: wgpu::RenderPipeline,
    outside_wire: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
    mesh_opaque: wgpu::RenderPipeline,
    mesh_decal: wgpu::RenderPipeline,
    mesh_blend_alpha: wgpu::RenderPipeline,
    mesh_blend_add: wgpu::RenderPipeline,
    mesh_water: wgpu::RenderPipeline,
    mesh_box_alpha: wgpu::RenderPipeline,
    road_project: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    impostor: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    ao: wgpu::RenderPipeline,
    bloom_pre: wgpu::RenderPipeline,
    bloom_down: wgpu::RenderPipeline,
    bloom_up: wgpu::RenderPipeline,
    godrays: wgpu::RenderPipeline,
    lum_down: wgpu::RenderPipeline,
    exposure_adapt: wgpu::RenderPipeline,
    post: Arc<wgpu::RenderPipeline>,
}

struct Samplers {
    aniso: u16,
    linear_clamp: wgpu::Sampler,
    linear_repeat: wgpu::Sampler,
    linear_mirror: wgpu::Sampler,
    nearest_clamp: wgpu::Sampler,
    mesh_tex: wgpu::Sampler,
    shadow_cmp: wgpu::Sampler,
    impostor: wgpu::Sampler,
}

impl Samplers {
    fn new(device: &wgpu::Device, aniso: u16) -> Self {
        let aniso = aniso.clamp(1, 16);
        let mk = |label, min, mag, mip, addr, a: u16| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: addr,
                address_mode_v: addr,
                address_mode_w: addr,
                mag_filter: mag,
                min_filter: min,
                mipmap_filter: mip,
                anisotropy_clamp: a,
                ..Default::default()
            })
        };
        let l = wgpu::FilterMode::Linear;
        let n = wgpu::FilterMode::Nearest;
        Self {
            aniso,
            linear_clamp: mk("s_linear_clamp", l, l, l, wgpu::AddressMode::ClampToEdge, 1),
            linear_repeat: mk("s_linear_repeat", l, l, l, wgpu::AddressMode::Repeat, aniso),
            linear_mirror: mk("s_linear_mirror", l, l, l, wgpu::AddressMode::MirrorRepeat, aniso),
            nearest_clamp: mk("s_nearest_clamp", n, n, n, wgpu::AddressMode::ClampToEdge, 1),
            mesh_tex: mk("s_mesh_tex", l, l, l, wgpu::AddressMode::Repeat, aniso),
            shadow_cmp: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("s_shadow"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: l,
                min_filter: l,
                mipmap_filter: n,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            }),
            impostor: mk("s_impostor", l, l, l, wgpu::AddressMode::ClampToEdge, 1),
        }
    }
}

struct GpuState {
    _target_format: wgpu::TextureFormat,
    layouts: Layouts,
    pipelines: Pipelines,
    samplers: Samplers,
    mipgen: MipmapGenerator,
    max_tex: u32,
    max_array_layers: u32,
    bc_supported: bool,

    // Static geometry.
    patch_vbo: wgpu::Buffer,
    patch_ebo: wgpu::Buffer,
    patch_index_count: u32,
    sea_vbo: wgpu::Buffer,
    sea_ebo: wgpu::Buffer,
    sea_index_count: u32,
    outside_vbo: wgpu::Buffer,
    outside_ebo: wgpu::Buffer,
    outside_index_count: u32,
    box_vbo: wgpu::Buffer,
    box_ebo: wgpu::Buffer,
    cyl_vbo: wgpu::Buffer,
    cyl_ebo: wgpu::Buffer,
    cyl_side_index_count: u32,
    cyl_index_count: u32,
    quad_vbo: wgpu::Buffer,

    // Fallbacks & shared terrain/atmosphere textures.
    fallback_white: Tex2d,
    fallback_gray: Tex2d,
    fallback_flat: Tex2d,
    fallback_clear: Tex2d,
    fallback_dtsmdi: Tex2d,
    fallback_height: Tex2d,
    fallback_uint: Tex2d,
    fallback_r8: Tex2d,
    fallback_shadow: Tex2d,
    fallback_exp: Tex2d,
    _default_mat_u: wgpu::Buffer,
    default_mat_bg: wgpu::BindGroup,

    height: Option<Tex2d>,
    size: [f32; 2],
    cell: f32,
    mask: Option<Tex2d>,
    mask_size: [f32; 2],
    holes: Option<Tex2d>,
    sat: Option<Tex2d>,
    detail: Option<Tex2d>,
    detail_rect: [f32; 4],
    has_sat: bool,
    sat_mips_dirty: bool,
    last_sat_mip: f32,
    palette: Tex2d,
    layers: Tex2d,
    layer_normals: Tex2d,
    impostors: Tex2d,
    flow: Option<Tex2d>,
    density: Option<Tex2d>,
    loot_heat: Option<Tex2d>,
    /// A coloured picture over the terrain, in place of the loot heatmap while there is one.
    overlay: Option<Tex2d>,
    mid_detail_tex: Option<Tex2d>,
    terrain_normal_tex: Option<Tex2d>,
    env_tex: Option<Tex2d>,
    /// The ripples of the water: the game's own, or made here.
    ripples_tex: Tex2d,
    atmosphere_tex: Option<Tex2d>,
    /// Pictures of the game's sky by path, with their inverted channels and channel order.
    sky_pictures: HashMap<String, (Tex2d, [f32; 4], [u32; 4])>,
    outside_sat_tex: Option<Tex2d>,
    outside_tex: Option<Tex2d>,
    outside_nopx_tex: Option<Tex2d>,

    // Cached scene bind groups (invalidated when bound textures change).
    terrain_tex_bg: Option<wgpu::BindGroup>,
    terrain_shadow_tex_bg: Option<wgpu::BindGroup>,
    outside_tex_bg: Option<wgpu::BindGroup>,
    water_tex_bg: Option<wgpu::BindGroup>,
    mesh_tex_bg: Option<wgpu::BindGroup>,
    scene_tex_rev: u64,

    // 3-cascade CSM shadow map (D2Array with 3 layers).
    shadow_map: Option<Tex2d>,
    shadow_layer_views: Option<[wgpu::TextureView; 3]>,
    shadow_alloc: u32,
    shadow_valid: bool,
    shadow_drawn: Option<usize>,
    shadow_light: Option<[[f32; 16]; 3]>,

    // Models & shared compressed/rgba textures.
    models: HashMap<(u32, u8), Model>,
    shared: HashMap<String, (Arc<Tex2d>, [f32; 4], [u32; 4])>,
    shared_use: HashMap<String, (usize, usize, u32)>,
    next_impostor: i32,
    gpu_bytes: usize,
    gpu_auto: usize,
    last_trim: f32,
    evictions_total: u64,

    // Per-viewport buffers and render targets.
    views: HashMap<u8, ViewGpu>,
}

/// CPU-side renderer state, upload queue, and lazy WGPU state.
#[derive(Default)]
pub struct Renderer {
    gpu: Option<GpuState>,
    uploads: Vec<Upload>,
    pub impostor_layers: ModelMap<u32, i32>,
    lod_counts: ModelMap<u32, u8>,
    model_tris: ModelMap<(u32, u8), u32>,
    occluders: HashMap<u32, (u8, Arc<Vec<[f32; 3]>>)>,
    pub error: Option<String>,
    pub stats: Stats,
    pub view_stats: [Stats; 3],
    /// Maximum card memory for models and textures in bytes, 0 for automatic.
    pub model_memory: usize,
    /// The card's own memory in bytes, 0 when unknown; see `card_memory`.
    pub card_memory: u64,
    pub evicted: Vec<(u32, u8)>,
    pub height_rev: u64,
    pub anisotropy: f32,
    pub shadow_size: i32,
    clock: Option<std::time::Instant>,
    /// A picture of the view on its way from the card.
    picture: Option<ViewPicture>,
}

/// Width of the pictures of the view, at most, in pixels.
const PICTURE_WIDTH: u32 = 1280;

struct ViewPicture {
    buffer: wgpu::Buffer,
    size: [u32; 2],
    /// Bytes from one row to the next.
    stride: u32,
    bgra: bool,
    to: std::sync::mpsc::Sender<image::RgbImage>,
}

impl Renderer {
    /// Asks the card for the picture taken in the frame before, once that frame was sent to it. It
    /// comes to the sender of [`Frame::picture`] a frame or two later.
    pub fn read_picture(&mut self) {
        let Some(ViewPicture { buffer, size: [w, h], stride, bgra, to }) = self.picture.take() else { return };
        let mapped = buffer.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |ready| {
            if ready.is_err() {
                return;
            }
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for row in mapped.slice(..).get_mapped_range().chunks(stride as usize).take(h as usize) {
                for p in row[..(w * 4) as usize].chunks_exact(4) {
                    rgb.extend(if bgra { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] });
                }
            }
            mapped.unmap();
            if let Some(img) = image::RgbImage::from_raw(w, h, rgb) {
                let _ = to.send(img);
            }
        });
    }

    pub fn drop_models(&mut self, keys: Vec<(u32, u8)>) {
        if !keys.is_empty() {
            self.uploads.push(Upload::DropModels(keys));
        }
    }

    pub fn reset_terrain(&mut self, h: &Heightmap) {
        self.uploads.retain(|u| {
            matches!(u, Upload::Palette { .. } | Upload::Layer { .. } | Upload::MapConfigTextures(_) | Upload::SkyPictures(..))
        });
        self.uploads.push(Upload::ClearModels);
        self.replace_height(h);
    }

    pub fn replace_height(&mut self, h: &Heightmap) {
        self.uploads
            .retain(|u| !matches!(u, Upload::Reset { .. } | Upload::Height { .. } | Upload::Holes { .. }));
        self.height_rev += 1;
        self.uploads.push(Upload::Reset {
            cols: h.cols as i32,
            rows: h.rows as i32,
            cell: h.cell,
            data: h.data.clone(),
        });
    }

    pub fn update_height(&mut self, h: &Heightmap, r: Rect) {
        self.height_rev += 1;
        let mut data = Vec::with_capacity(r.width() * r.height());
        for j in r.y0..=r.y1 {
            data.extend_from_slice(&h.data[j * h.cols + r.x0..=j * h.cols + r.x1]);
        }
        self.uploads.push(Upload::Height {
            x: r.x0 as i32,
            y: r.y0 as i32,
            w: r.width() as i32,
            h: r.height() as i32,
            data,
        });
    }

    pub fn set_mask(&mut self, m: &dz_core::terrain::MaskMap) {
        let (width, height, data) = prepare_mask_upload(m);
        self.set_mask_prepared(width, height, data);
    }

    pub fn set_mask_prepared(&mut self, width: i32, height: i32, data: Vec<u8>) {
        self.uploads.push(Upload::Mask { width, height, data });
    }

    pub fn set_flow(&mut self, width: usize, height: usize, data: Vec<u8>) {
        self.uploads.push(Upload::Flow { width: width as i32, height: height as i32, data });
    }

    pub fn set_density(&mut self, width: usize, height: usize, data: Vec<u8>) {
        self.uploads.push(Upload::Density { width: width as i32, height: height as i32, data });
    }

    pub fn set_loot_heat(&mut self, width: usize, height: usize, data: Vec<u8>) {
        self.uploads.push(Upload::LootHeat { width: width as i32, height: height as i32, data });
    }

    /// Lays a picture over the whole terrain, row 0 on the south edge; an empty one takes it away.
    pub fn set_overlay(&mut self, width: usize, height: usize, rgba: Vec<u8>) {
        self.uploads.push(Upload::Overlay { width: width as i32, height: height as i32, rgba });
    }

    pub fn set_holes(&mut self, w: &dz_core::world::World) {
        let (cols, rows) = (w.height.cols, w.height.rows);
        let mut data = Vec::new();
        if !w.holes.is_empty() || !w.tunnel_holes.is_empty() {
            data = vec![0u8; cols * rows];
            for [x, y] in w.holes.iter().chain(&w.tunnel_holes) {
                if let Some(cell) = data.get_mut(*y as usize * cols + *x as usize) {
                    *cell = 1;
                }
            }
        }
        self.uploads.push(Upload::Holes { width: cols as i32, height: rows as i32, data });
    }

    pub fn update_mask_data(&mut self, m: &dz_core::terrain::MaskMap, r: Rect, data: Vec<u8>) -> bool {
        if m.width.max(m.height) > 16384 {
            return false;
        }
        self.uploads.push(Upload::MaskRect {
            x: r.x0 as i32,
            y: r.y0 as i32,
            w: r.width() as i32,
            h: r.height() as i32,
            data,
        });
        true
    }

    pub fn update_mask(&mut self, m: &dz_core::terrain::MaskMap, r: Rect) {
        let f = m.width.max(m.height).div_ceil(16384).max(1);
        if f > 1 {
            let (w, h) = (m.width / f, m.height / f);
            if w == 0 || h == 0 {
                return;
            }
            let (x0, y0) = ((r.x0 / f).min(w - 1), (r.y0 / f).min(h - 1));
            let (x1, y1) = ((r.x1 / f).min(w - 1), (r.y1 / f).min(h - 1));
            let mut data = Vec::with_capacity((x1 - x0 + 1) * (y1 - y0 + 1));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    data.push(m.at(x * f, y * f));
                }
            }
            self.uploads.push(Upload::MaskRect {
                x: x0 as i32,
                y: y0 as i32,
                w: (x1 - x0 + 1) as i32,
                h: (y1 - y0 + 1) as i32,
                data,
            });
            return;
        }
        let mut data = Vec::with_capacity(r.width() * r.height());
        for y in r.y0..=r.y1 {
            data.extend_from_slice(&m.data[y * m.width + r.x0..=y * m.width + r.x1]);
        }
        self.uploads.push(Upload::MaskRect {
            x: r.x0 as i32,
            y: r.y0 as i32,
            w: r.width() as i32,
            h: r.height() as i32,
            data,
        });
    }

    pub fn set_satellite(&mut self, s: Option<&dz_core::terrain::RgbImage>) {
        self.set_satellite_prepared(s.map(prepare_satellite_rgba));
    }

    pub fn set_satellite_prepared(&mut self, prepared: Option<(i32, i32, Vec<u8>)>) {
        match prepared {
            Some((width, height, rgba)) => {
                self.uploads.push(Upload::Satellite { width, height, rgba });
            }
            None => self.uploads.push(Upload::NoSatellite),
        }
    }

    pub fn update_satellite(&mut self, s: &dz_core::terrain::RgbImage, r: dz_core::satmod::PixelRect) {
        let (tw, th) = if s.width.max(s.height) > 4096 { (4096usize, 4096usize) } else { (s.width, s.height) };
        if s.width == 0 || s.height == 0 {
            return;
        }
        let (x0, y0) = (r.x0 * tw / s.width, r.y0 * th / s.height);
        let (x1, y1) = (
            ((r.x1 + 1) * tw).div_ceil(s.width).min(tw).max(x0 + 1) - 1,
            ((r.y1 + 1) * th).div_ceil(s.height).min(th).max(y0 + 1) - 1,
        );
        let mut rgb = Vec::with_capacity((x1 - x0 + 1) * (y1 - y0 + 1) * 3);
        for y in y0..=y1 {
            let sy = ((y * 2 + 1) * s.height / (th * 2)).min(s.height - 1);
            for x in x0..=x1 {
                let sx = ((x * 2 + 1) * s.width / (tw * 2)).min(s.width - 1);
                let o = (sy * s.width + sx) * 3;
                rgb.extend_from_slice(&s.data[o..o + 3]);
            }
        }
        self.uploads.push(Upload::SatelliteRect {
            x: x0 as i32,
            y: y0 as i32,
            w: (x1 - x0 + 1) as i32,
            h: (y1 - y0 + 1) as i32,
            rgb,
        });
    }

    pub fn set_detail(&mut self, s: &dz_core::terrain::RgbImage, cx: f32, cz: f32, world: f32) -> [f32; 4] {
        const SIDE: usize = 2048;
        let side = SIDE.min(s.width).min(s.height);
        let px = (cx / world * s.width as f32) as i64 - side as i64 / 2;
        let py = ((1.0 - cz / world) * s.height as f32) as i64 - side as i64 / 2;
        let x0 = px.clamp(0, (s.width - side) as i64) as usize;
        let y0 = py.clamp(0, (s.height - side) as i64) as usize;
        let mut rgb = Vec::with_capacity(side * side * 3);
        for y in y0..y0 + side {
            rgb.extend_from_slice(&s.data[(y * s.width + x0) * 3..(y * s.width + x0 + side) * 3]);
        }
        let rect = [
            x0 as f32 / s.width as f32,
            y0 as f32 / s.height as f32,
            side as f32 / s.width as f32,
            side as f32 / s.height as f32,
        ];
        self.uploads.push(Upload::Detail { width: side as i32, height: side as i32, rgb, rect });
        rect
    }

    pub fn set_palette(&mut self, colors: Vec<[u8; 3]>, averages: Vec<[u8; 3]>) {
        self.uploads.push(Upload::Palette { colors, averages });
    }

    pub fn set_layer(&mut self, index: usize, size: usize, rgba: Vec<u8>, normal: Vec<u8>) {
        self.uploads.push(Upload::Layer {
            index: index as i32,
            size: size as i32,
            rgba,
            normal,
        });
    }

    /// Gives the card new pictures of the sky and drops those not in `keep`.
    pub fn set_sky_pictures(&mut self, new: Vec<SkyPicture>, keep: std::collections::HashSet<String>) {
        self.uploads.push(Upload::SkyPictures(new, keep));
    }

    pub fn set_map_config_textures(&mut self, a: &crate::models::MapConfigAssets) {
        let pack = |t: &Option<crate::models::DecodedTexture>| {
            t.as_ref().map(|d| (d.width as i32, d.height as i32, d.rgba.clone()))
        };
        self.uploads.push(Upload::MapConfigTextures(Box::new(MapConfigTexturesUpload {
            mid_detail: pack(&a.mid_detail),
            terrain_normal: pack(&a.terrain_normal),
            env_texture: pack(&a.env_texture),
            ripples: pack(&a.ripples),
            atmosphere_texture: pack(&a.atmosphere_texture),
            outside_satellite: pack(&a.outside_satellite),
            outside_texture: pack(&a.outside_texture),
            outside_nopx: pack(&a.outside_nopx),
        })));
    }

    pub fn add_mesh(&mut self, m: MeshData) {
        self.uploads.push(Upload::Mesh(Box::new(m)));
    }

    pub fn update_mesh_vertices(&mut self, key: (u32, u8), vertices: Vec<f32>) {
        // Coalesce multiple updates for the same dynamic mesh key within one frame.
        if let Some(Upload::UpdateMeshVertices { vertices: prev, .. }) = self
            .uploads
            .iter_mut()
            .rev()
            .find(|u| matches!(u, Upload::UpdateMeshVertices { key: k, .. } if *k == key))
        {
            *prev = vertices;
            return;
        }
        self.uploads.push(Upload::UpdateMeshVertices { key, vertices });
    }

    fn keep_occluder(&mut self, m: &MeshData) {
        const MAX_TRIANGLES: usize = 40_000;
        if m.water || m.decal || m.conform || m.key.0 >= crate::viewport::MISSION_BASE {
            return;
        }
        if self.occluders.get(&m.key.0).is_some_and(|o| o.0 >= m.key.1) {
            return;
        }
        let solid = |shading: Option<usize>, texture: Option<usize>| {
            let name = texture
                .and_then(|t| m.textures.get(t))
                .map(|t| t.0.to_ascii_lowercase())
                .unwrap_or_default();
            let see_through =
                name.contains("_ca.") || name.ends_with(",ca)") || name.contains("window") || name.contains("glass");
            !see_through
                && shading.and_then(|s| m.shadings.get(s)).is_some_and(|s| {
                    matches!(
                        s.kind,
                        forest_core::model3d::ShadingKind::Super | forest_core::model3d::ShadingKind::Multi
                    ) && s.alpha_test == 0.0
                        && s.blend == forest_core::model3d::Blend::Opaque
                        && !s.hidden
                })
        };
        let mut tris = Vec::new();
        for &(first, count, texture, shading) in &m.batches {
            if !solid(shading, texture) {
                continue;
            }
            for &i in &m.indices[first as usize..(first + count) as usize] {
                let v = i as usize * 10;
                if let Some(p) = m.vertices.get(v..v + 3) {
                    tris.push([p[0], p[1], p[2]]);
                }
            }
        }
        if tris.len() >= 3 && tris.len() / 3 <= MAX_TRIANGLES {
            self.occluders.insert(m.key.0, (m.key.1, Arc::new(tris)));
        }
    }

    pub fn best_lod(&self, model: u32, want: u8) -> Option<(u8, u32)> {
        let last = self.lod_counts.get(&model).map_or(want, |c| c.saturating_sub(1)).max(want);
        (want..=last)
            .chain((0..want).rev())
            .find_map(|l| self.model_tris.get(&(model, l)).map(|&t| (l, t)))
    }

    pub fn has_model(&self, key: (u32, u8)) -> bool {
        self.model_tris.contains_key(&key)
    }

    pub fn loaded_count(&self) -> usize {
        self.stats.models as usize + self.impostor_layers.len()
    }

    pub fn snapshot(&self) -> RenderSnapshot {
        RenderSnapshot::new(
            self.height_rev,
            self.impostor_layers.clone(),
            self.lod_counts.clone(),
            self.model_tris.clone(),
            self.occluders.iter().map(|(&k, (_, tris))| (k, Arc::clone(tris))).collect(),
        )
    }

    /// Lets go of the models and the large pictures of a project that was closed, once.
    fn let_go(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target_format: wgpu::TextureFormat) {
        if self.gpu.as_ref().is_none_or(|g| g.height.is_none()) {
            return;
        }
        self.process_uploads(device, queue, encoder, target_format);
        if let Some(gpu) = &mut self.gpu {
            (gpu.height, gpu.mask, gpu.sat, gpu.detail) = (None, None, None, None);
            gpu.has_sat = false;
            gpu.terrain_tex_bg = None;
            gpu.terrain_shadow_tex_bg = None;
            gpu.scene_tex_rev = gpu.scene_tex_rev.wrapping_add(1);
        }
    }

    pub fn clear_models(&mut self) {
        self.uploads.retain(|u| !matches!(u, Upload::Mesh(_) | Upload::UpdateMeshVertices { .. }));
        self.uploads.push(Upload::ClearModels);
    }

    pub fn gpu_bytes(&self) -> usize {
        self.gpu.as_ref().map_or(0, |g| g.gpu_bytes)
    }

    pub fn memory_stats(&self) -> MemoryStats {
        let Some(g) = &self.gpu else {
            return MemoryStats {
                budget_bytes: if self.model_memory > 0 { self.model_memory } else { model_budget(self.card_memory) },
                card_memory_bytes: self.card_memory,
                upload_queue: self.uploads.len(),
                ..Default::default()
            };
        };
        let textures_bytes: usize = g.shared_use.values().map(|u| u.1).sum();
        let geometry_bytes: usize = g.models.values().map(|m| m.bytes).sum();
        let budget_bytes = if self.model_memory > 0 { self.model_memory } else { g.gpu_auto };
        MemoryStats {
            textures_bytes,
            geometry_bytes,
            total_model_bytes: g.gpu_bytes,
            budget_bytes,
            card_memory_bytes: self.card_memory,
            texture_count: g.shared_use.len(),
            model_count: g.models.len(),
            upload_queue: self.uploads.len(),
            evictions_total: g.evictions_total,
        }
    }

    pub fn memory_report(&self) -> String {
        let Some(g) = &self.gpu else {
            return format!("textures=0 tex_mb=0 models=0 buf_mb=0 uploads={}", self.uploads.len());
        };
        let tex: usize = g.shared_use.values().map(|u| u.1).sum();
        let buffers: usize = g.models.values().map(|m| m.bytes).sum();
        format!(
            "textures={} tex_mb={} models={} buf_mb={} uploads={}",
            g.shared_use.len(),
            tex >> 20,
            g.models.len(),
            buffers >> 20,
            self.uploads.len()
        )
    }

    fn now(&mut self) -> f32 {
        self.clock.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f32()
    }

    fn ensure_gpu(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_format: wgpu::TextureFormat,
    ) -> &mut GpuState {
        if self.gpu.is_none() {
            let aniso = (self.anisotropy.round() as u16).clamp(1, 16);
            let mut gpu = GpuState::new(device, queue, encoder, target_format, aniso);
            gpu.gpu_auto = model_budget(self.card_memory);
            self.gpu = Some(gpu);
        }
        let gpu = self.gpu.as_mut().unwrap();
        let wanted_aniso = (self.anisotropy.round() as u16).clamp(1, 16);
        if gpu.samplers.aniso != wanted_aniso {
            gpu.samplers = Samplers::new(device, wanted_aniso);
            for view in gpu.views.values_mut() {
                view.invalidate_sampler_bgs(device, &gpu.layouts, &gpu.samplers);
            }
        }
        gpu
    }

    fn process_uploads(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_format: wgpu::TextureFormat,
    ) {
        self.ensure_gpu(device, queue, encoder, target_format);
        let started = std::time::Instant::now();
        let now = self.now();
        let mut meshes_this_frame = 0;
        let mut dirty_layers: Vec<u32> = Vec::new();
        let mut dirty_layer_normals: Vec<u32> = Vec::new();
        let mut sat_rect_this_frame = false;
        let mut rest = Vec::new();
        let uploads = std::mem::take(&mut self.uploads);

        for u in uploads {
            match u {
                Upload::Reset { cols, rows, cell, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    let w = cols.max(1) as u32;
                    let h = rows.max(1) as u32;
                    let tex = Tex2d::empty(
                        device,
                        "height",
                        w,
                        h,
                        wgpu::TextureFormat::R32Float,
                        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        1,
                        1,
                    );
                    if data.len() >= (w * h) as usize {
                        queue.write_texture(
                            tex.tex.as_image_copy(),
                            bytemuck::cast_slice(&data[..(w * h) as usize]),
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(w * 4),
                                rows_per_image: Some(h),
                            },
                            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                        );
                    }
                    gpu.height = Some(tex);
                    gpu.size = [cols as f32, rows as f32];
                    gpu.cell = cell;
                    gpu.terrain_tex_bg = None;
                    gpu.terrain_shadow_tex_bg = None;
                    gpu.outside_tex_bg = None;
                    gpu.water_tex_bg = None;
                    gpu.mesh_tex_bg = None;
                    gpu.scene_tex_rev = gpu.scene_tex_rev.wrapping_add(1);
                }
                Upload::Height { x, y, w, h, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    if let (Some(tex), true) = (&gpu.height, x >= 0 && y >= 0 && w > 0 && h > 0) {
                        let (ux, uy, uw, uh) = (x as u32, y as u32, w as u32, h as u32);
                        if data.len() >= (uw * uh) as usize {
                            queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &tex.tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d { x: ux, y: uy, z: 0 },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                bytemuck::cast_slice(&data[..(uw * uh) as usize]),
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(uw * 4),
                                    rows_per_image: Some(uh),
                                },
                                wgpu::Extent3d { width: uw, height: uh, depth_or_array_layers: 1 },
                            );
                        }
                    }
                }
                Upload::Flow { width, height, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    upload_r8_linear(device, queue, &mut gpu.flow, "flow", width, height, &data);
                    gpu.terrain_tex_bg = None;
                }
                Upload::Density { width, height, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    upload_r8_linear(device, queue, &mut gpu.density, "density", width, height, &data);
                    gpu.terrain_tex_bg = None;
                }
                Upload::LootHeat { width, height, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    upload_r8_linear(device, queue, &mut gpu.loot_heat, "loot_heat", width, height, &data);
                    gpu.terrain_tex_bg = None;
                }
                Upload::Overlay { width, height, rgba } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    upload_flat(device, queue, &mut gpu.overlay, "overlay", width, height, &rgba, wgpu::TextureFormat::Rgba8Unorm, 4);
                    gpu.terrain_tex_bg = None;
                }
                Upload::Holes { width, height, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    if data.is_empty() || width <= 0 || height <= 0 {
                        gpu.holes = None;
                    } else {
                        let (w, h) = (width as u32, height as u32);
                        let tex = Tex2d::empty(
                            device,
                            "holes",
                            w,
                            h,
                            wgpu::TextureFormat::R8Uint,
                            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                            1,
                            1,
                        );
                        if data.len() >= (w * h) as usize {
                            queue.write_texture(
                                tex.tex.as_image_copy(),
                                &data[..(w * h) as usize],
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(w),
                                    rows_per_image: Some(h),
                                },
                                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                            );
                        }
                        gpu.holes = Some(tex);
                    }
                    gpu.terrain_tex_bg = None;
                }
                Upload::Mask { width, height, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    let (w, h) = (width.max(1) as u32, height.max(1) as u32);
                    let tex = Tex2d::empty(
                        device,
                        "mask",
                        w,
                        h,
                        wgpu::TextureFormat::R8Uint,
                        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        1,
                        1,
                    );
                    if data.len() >= (w * h) as usize {
                        queue.write_texture(
                            tex.tex.as_image_copy(),
                            &data[..(w * h) as usize],
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(w),
                                rows_per_image: Some(h),
                            },
                            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                        );
                    }
                    gpu.mask = Some(tex);
                    gpu.mask_size = [width as f32, height as f32];
                    gpu.terrain_tex_bg = None;
                }
                Upload::MaskRect { x, y, w, h, data } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    if let (Some(tex), true) = (&gpu.mask, x >= 0 && y >= 0 && w > 0 && h > 0) {
                        let (ux, uy, uw, uh) = (x as u32, y as u32, w as u32, h as u32);
                        if data.len() >= (uw * uh) as usize {
                            queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &tex.tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d { x: ux, y: uy, z: 0 },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &data[..(uw * uh) as usize],
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(uw),
                                    rows_per_image: Some(uh),
                                },
                                wgpu::Extent3d { width: uw, height: uh, depth_or_array_layers: 1 },
                            );
                        }
                    }
                }
                Upload::Satellite { width, height, rgba } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    let tex = Tex2d::from_rgba8(
                        device,
                        queue,
                        &gpu.mipgen,
                        encoder,
                        "satellite",
                        width.max(1) as u32,
                        height.max(1) as u32,
                        &rgba,
                        true,
                    );
                    gpu.sat = Some(tex);
                    gpu.has_sat = true;
                    gpu.sat_mips_dirty = false;
                    gpu.terrain_tex_bg = None;
                }
                Upload::SatelliteRect { x, y, w, h, rgb } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    if let (Some(tex), true) = (&gpu.sat, x >= 0 && y >= 0 && w > 0 && h > 0) {
                        let (ux, uy, uw, uh) = (x as u32, y as u32, w as u32, h as u32);
                        let rgba = rgb_to_rgba(&rgb);
                        if rgba.len() >= (uw * uh * 4) as usize {
                            queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &tex.tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d { x: ux, y: uy, z: 0 },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &rgba[..(uw * uh * 4) as usize],
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(uw * 4),
                                    rows_per_image: Some(uh),
                                },
                                wgpu::Extent3d { width: uw, height: uh, depth_or_array_layers: 1 },
                            );
                            sat_rect_this_frame = true;
                            gpu.sat_mips_dirty = true;
                        }
                    }
                }
                Upload::NoSatellite => {
                    let gpu = self.gpu.as_mut().unwrap();
                    gpu.has_sat = false;
                    gpu.sat_mips_dirty = false;
                }
                Upload::Detail { width, height, rgb, rect } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    let rgba = rgb_to_rgba(&rgb);
                    let tex = Tex2d::from_rgba8(
                        device,
                        queue,
                        &gpu.mipgen,
                        encoder,
                        "detail",
                        width.max(1) as u32,
                        height.max(1) as u32,
                        &rgba,
                        true,
                    );
                    gpu.detail = Some(tex);
                    gpu.detail_rect = rect;
                    gpu.terrain_tex_bg = None;
                }
                Upload::Palette { colors, averages } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    let mut d = vec![128u8; 256 * 2 * 4];
                    for (i, c) in colors.iter().take(256).enumerate() {
                        let o = i * 4;
                        d[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                    for (i, c) in averages.iter().take(256).enumerate() {
                        let o = (256 + i) * 4;
                        d[o..o + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                    queue.write_texture(
                        gpu.palette.tex.as_image_copy(),
                        &d,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(256 * 4),
                            rows_per_image: Some(2),
                        },
                        wgpu::Extent3d { width: 256, height: 2, depth_or_array_layers: 1 },
                    );
                }
                Upload::Layer { index, size, rgba, normal } => {
                    let gpu = self.gpu.as_mut().unwrap();
                    if (0..64).contains(&index) && size == 512 && rgba.len() >= 512 * 512 * 4 {
                        let layer = index as u32;
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &gpu.layers.tex,
                                mip_level: 0,
                                origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                                aspect: wgpu::TextureAspect::All,
                            },
                            &rgba[..512 * 512 * 4],
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(512 * 4),
                                rows_per_image: Some(512),
                            },
                            wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
                        );
                        if !dirty_layers.contains(&layer) {
                            dirty_layers.push(layer);
                        }
                        if normal.len() >= 512 * 512 * 4 {
                            queue.write_texture(
                                wgpu::TexelCopyTextureInfo {
                                    texture: &gpu.layer_normals.tex,
                                    mip_level: 0,
                                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                                    aspect: wgpu::TextureAspect::All,
                                },
                                &normal[..512 * 512 * 4],
                                wgpu::TexelCopyBufferLayout {
                                    offset: 0,
                                    bytes_per_row: Some(512 * 4),
                                    rows_per_image: Some(512),
                                },
                                wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
                            );
                            if !dirty_layer_normals.contains(&layer) {
                                dirty_layer_normals.push(layer);
                            }
                        }
                    }
                }
                Upload::MapConfigTextures(pack) => {
                    let gpu = self.gpu.as_mut().unwrap();
                    let mut make = |img: Option<(i32, i32, Vec<u8>)>, label: &str| {
                        img.and_then(|(w, h, rgba)| {
                            (w > 0 && h > 0).then(|| {
                                Tex2d::from_rgba8(
                                    device,
                                    queue,
                                    &gpu.mipgen,
                                    encoder,
                                    label,
                                    w as u32,
                                    h as u32,
                                    &rgba,
                                    true,
                                )
                            })
                        })
                    };
                    gpu.mid_detail_tex = make(pack.mid_detail, "mid_detail");
                    gpu.terrain_normal_tex = make(pack.terrain_normal, "terrain_normal");
                    gpu.env_tex = make(pack.env_texture, "env_tex");
                    if let Some(tex) = make(pack.ripples, "ripples") {
                        gpu.ripples_tex = tex;
                    }
                    gpu.atmosphere_tex = make(pack.atmosphere_texture, "atmosphere_tex");
                    gpu.outside_sat_tex = make(pack.outside_satellite, "outside_sat");
                    gpu.outside_tex = make(pack.outside_texture, "outside_tex");
                    gpu.outside_nopx_tex = make(pack.outside_nopx, "outside_nopx");
                    gpu.terrain_tex_bg = None;
                    gpu.outside_tex_bg = None;
                    gpu.water_tex_bg = None;
                    gpu.mesh_tex_bg = None;
                    gpu.scene_tex_rev = gpu.scene_tex_rev.wrapping_add(1);
                    for v in gpu.views.values_mut() {
                        v.sky_bg = None;
                    }
                }
                Upload::SkyPictures(new, keep) => {
                    let gpu = self.gpu.as_mut().unwrap();
                    gpu.sky_pictures.retain(|name, _| keep.contains(name));
                    for p in new {
                        let blocks = p.raw.as_ref().filter(|_| gpu.bc_supported).and_then(|raw| upload_blocks(device, queue, &p.path, raw));
                        let made = match (blocks, &p.rgba) {
                            (Some((tex, inv, order, _)), _) => Some((tex, inv, order)),
                            (None, Some((w, h, rgba))) => Some((Tex2d::from_rgba8(device, queue, &gpu.mipgen, encoder, &p.path, *w, *h, rgba, false), [0.0; 4], [0, 1, 2, 3])),
                            (None, None) => None,
                        };
                        if let Some(made) = made {
                            gpu.sky_pictures.insert(p.path, made);
                        }
                    }
                    for v in gpu.views.values_mut() {
                        v.sky_bg = None;
                    }
                }
                Upload::ClearModels => {
                    let gpu = self.gpu.as_mut().unwrap();
                    gpu.models.clear();
                    gpu.shared.clear();
                    gpu.shared_use.clear();
                    gpu.gpu_bytes = 0;
                    gpu.next_impostor = 0;
                    self.evicted.clear();
                    self.lod_counts.clear();
                    self.model_tris.clear();
                    self.occluders.clear();
                    self.impostor_layers.clear();
                }
                Upload::DropModels(keys) => {
                    let gpu = self.gpu.as_mut().unwrap();
                    for key in keys {
                        self.model_tris.remove(&key);
                        let Some(m) = gpu.models.remove(&key) else { continue };
                        gpu.gpu_bytes = gpu.gpu_bytes.saturating_sub(m.bytes);
                        for name in &m.textures {
                            let Some(u) = gpu.shared_use.get_mut(name) else { continue };
                            u.0 = u.0.saturating_sub(1);
                            if u.0 == 0 {
                                let size = u.1;
                                gpu.shared_use.remove(name);
                                gpu.shared.remove(name);
                                gpu.gpu_bytes = gpu.gpu_bytes.saturating_sub(size);
                            }
                        }
                    }
                }
                Upload::Mesh(m) => {
                    let priority = m.key.0 >= crate::walk_mode::WALK_CHAR_BASE;
                    if !priority && meshes_this_frame >= 1 && started.elapsed().as_secs_f32() > 0.004 {
                        rest.push(Upload::Mesh(m));
                        continue;
                    }
                    if !priority {
                        meshes_this_frame += 1;
                    }
                    self.upload_mesh(device, queue, encoder, *m, now);
                }
                Upload::UpdateMeshVertices { key, vertices } => {
                    if let Some(gpu) = self.gpu.as_ref() {
                        if let Some(mesh) = gpu.models.get(&key) {
                            let bytes = bytemuck::cast_slice::<f32, u8>(&vertices);
                            if bytes.len() as u64 <= mesh.vbo.size() {
                                queue.write_buffer(&mesh.vbo, 0, bytes);
                            }
                        }
                    }
                }
            }
        }

        let gpu = self.gpu.as_mut().unwrap();
        for layer in dirty_layers {
            gpu.mipgen.generate_layer(device, encoder, &gpu.layers.tex, layer, gpu.layers.mips);
        }
        for layer in dirty_layer_normals {
            gpu.mipgen.generate_layer(device, encoder, &gpu.layer_normals.tex, layer, gpu.layer_normals.mips);
        }
        if gpu.sat_mips_dirty {
            if !sat_rect_this_frame || now - gpu.last_sat_mip >= 0.2 {
                if let Some(sat) = &gpu.sat {
                    gpu.mipgen.generate_2d(device, encoder, &sat.tex, sat.mips);
                }
                gpu.sat_mips_dirty = false;
                gpu.last_sat_mip = now;
            }
        }
        self.uploads.extend(rest);
    }

    fn upload_mesh(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        m: MeshData,
        now: f32,
    ) {
        if let Some(levels) = &m.impostor {
            let gpu = self.gpu.as_mut().unwrap();
            if (gpu.next_impostor as u32) < gpu.max_array_layers && !self.impostor_layers.contains_key(&m.key.0) {
                let layer = gpu.next_impostor;
                gpu.next_impostor += 1;
                for (level, (side, rgba)) in levels.iter().enumerate() {
                    let lvl = level as u32;
                    let s = *side as u32;
                    if lvl < gpu.impostors.mips && s > 0 && rgba.len() >= (s * s * 4) as usize {
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &gpu.impostors.tex,
                                mip_level: lvl,
                                origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                                aspect: wgpu::TextureAspect::All,
                            },
                            &rgba[..(s * s * 4) as usize],
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(s * 4),
                                rows_per_image: Some(s),
                            },
                            wgpu::Extent3d { width: s, height: s, depth_or_array_layers: 1 },
                        );
                    }
                }
                self.impostor_layers.insert(m.key.0, layer);
            }
        }
        self.lod_counts.insert(m.key.0, m.lod_count.max(1));
        self.keep_occluder(&m);

        let gpu = self.gpu.as_mut().unwrap();
        if m.indices.is_empty() || gpu.models.contains_key(&m.key) {
            return;
        }
        let triangles = m.indices.len() as u32 / 3;
        self.model_tris.insert(m.key, triangles);

        let vbo_bytes = bytemuck::cast_slice::<f32, u8>(&m.vertices);
        let ebo_bytes = bytemuck::cast_slice::<u32, u8>(&m.indices);
        let vbo = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh_vbo"),
            size: vbo_bytes.len().max(4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&vbo, 0, vbo_bytes);
        let ebo = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh_ebo"),
            size: ebo_bytes.len().max(4) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&ebo, 0, ebo_bytes);

        let mut textures: Vec<(Arc<Tex2d>, [f32; 4], [u32; 4])> = Vec::with_capacity(m.textures.len());
        let mut held: Vec<String> = Vec::with_capacity(m.textures.len());
        for (i, (name, w, h, rgba)) in m.textures.iter().enumerate() {
            if !held.contains(name) {
                held.push(name.clone());
            }
            let raw = m.raw.get(i).and_then(|r| r.as_ref());
            let side = raw.and_then(|r| r.mips.first()).map_or((*w).max(*h), |mip| mip.0.max(mip.1));
            if let (Some(have), Some((_, _, had_side))) = (gpu.shared.get(name), gpu.shared_use.get(name)) {
                if *had_side >= side {
                    textures.push(have.clone());
                    continue;
                }
            }

            let mut uploaded: Option<(Arc<Tex2d>, [f32; 4], [u32; 4], usize)> = None;
            if let Some(raw) = raw {
                if gpu.bc_supported {
                    uploaded = upload_blocks(device, queue, name, raw).map(|(tex, inv, swz, bytes)| (Arc::new(tex), inv, swz, bytes));
                }
            }

            let (tex_arc, inv, swz, size) = uploaded.unwrap_or_else(|| {
                let tex = Tex2d::from_rgba8(device, queue, &gpu.mipgen, encoder, name, *w, *h, rgba, true);
                let sz = (*w as usize) * (*h as usize) * 16 / 3;
                (Arc::new(tex), [0.0; 4], [0, 1, 2, 3], sz)
            });

            let refs = match gpu.shared_use.get(name) {
                Some(u) => {
                    gpu.gpu_bytes = gpu.gpu_bytes.saturating_sub(u.1);
                    u.0
                }
                None => 0,
            };
            let size = bytes_taken(size);
            gpu.shared_use.insert(name.clone(), (refs, size, side));
            gpu.gpu_bytes += size;
            gpu.shared.insert(name.clone(), (tex_arc.clone(), inv, swz));
            textures.push((tex_arc, inv, swz));
        }

        let create_mat_uniforms = |u_data: &MatUniforms, views: [&wgpu::TextureView; 15]| {
            let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("mat_u"),
                size: std::mem::size_of::<MatUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(u_data));
            let mut entries = Vec::with_capacity(16);
            entries.push(wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() });
            for (k, v) in views.iter().enumerate() {
                entries.push(wgpu::BindGroupEntry {
                    binding: k as u32 + 1,
                    resource: wgpu::BindingResource::TextureView(v),
                });
            }
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mesh_mat_bg"),
                layout: &gpu.layouts.mesh_mat,
                entries: &entries,
            });
            let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow_mat_bg"),
                layout: &gpu.layouts.shadow_mat,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(views[0]) },
                ],
            });
            (uniform_buf, bind_group, shadow_bind_group)
        };

        use forest_core::model3d::{Blend, ShadingKind};
        let mut batches = Vec::with_capacity(m.batches.len());
        let mut batch_pass = Vec::with_capacity(m.batches.len());
        let default_swz = [0u32, 1, 2, 3];
        let mut default_identity_swz = [[0u32; 4]; 15];
        for s in &mut default_identity_swz {
            *s = default_swz;
        }

        for (f, c, t, sh) in &m.batches {
            let base_slot = t.and_then(|i| textures.get(i));
            let shading = sh.and_then(|i| m.shadings.get(i));
            if shading.is_some_and(|s| s.hidden) {
                continue;
            }
            let has_base = base_slot.is_some();

            let mat = shading.map(|s| {
                let defaults: [&Tex2d; 15] = match s.kind {
                    ShadingKind::Multi => [
                        &gpu.fallback_gray, &gpu.fallback_gray, &gpu.fallback_gray, &gpu.fallback_gray,
                        &gpu.fallback_clear, &gpu.fallback_clear, &gpu.fallback_white, &gpu.fallback_flat,
                        &gpu.fallback_flat, &gpu.fallback_flat, &gpu.fallback_flat, &gpu.fallback_dtsmdi,
                        &gpu.fallback_dtsmdi, &gpu.fallback_dtsmdi, &gpu.fallback_dtsmdi,
                    ],
                    _ => [
                        &gpu.fallback_gray, &gpu.fallback_flat, &gpu.fallback_gray, &gpu.fallback_clear,
                        &gpu.fallback_white, &gpu.fallback_white, &gpu.fallback_gray, &gpu.fallback_gray,
                        &gpu.fallback_gray, &gpu.fallback_gray, &gpu.fallback_gray, &gpu.fallback_gray,
                        &gpu.fallback_gray, &gpu.fallback_gray, &gpu.fallback_gray,
                    ],
                };
                let mut map_views: [&wgpu::TextureView; 15] = std::array::from_fn(|k| &defaults[k].view);
                if s.kind == ShadingKind::Tree {
                    map_views[3] = &gpu.fallback_gray.view;
                }
                let mut inv = [[0.0f32; 4]; 15];
                let mut swz = default_identity_swz;
                for k in 0..15 {
                    if let Some((tex_arc, flip, s_arr)) = s.maps[k].and_then(|i| textures.get(i)) {
                        map_views[k] = &tex_arc.view;
                        inv[k] = *flip;
                        swz[k] = *s_arr;
                    }
                }
                // The face's own texture is the colour, also of the first layer of a Multi
                // material, which then only fills in for faces without one.
                if let Some((tex_arc, flip, s_arr)) = base_slot {
                    map_views[0] = &tex_arc.view;
                    inv[0] = *flip;
                    swz[0] = *s_arr;
                } else if !s.multi() {
                    map_views[0] = &gpu.fallback_gray.view;
                    inv[0] = [0.0; 4];
                    swz[0] = default_swz;
                }
                let mut xf = [[0.0f32; 4]; 15];
                let mut xo = [[0.0f32; 4]; 15];
                for k in 0..15 {
                    xf[k] = s.xf[k];
                    xo[k] = [s.xo[k][0], s.xo[k][1], s.xo[k][2], 0.0];
                }
                let mc = [
                    [s.emissive[0], s.emissive[1], s.emissive[2], 0.0],
                    [s.ambient[0], s.ambient[1], s.ambient[2], 0.0],
                    [s.diffuse[0], s.diffuse[1], s.diffuse[2], 0.0],
                    [s.forced_diffuse[0], s.forced_diffuse[1], s.forced_diffuse[2], 0.0],
                    [s.specular[0], s.specular[1], s.specular[2], 0.0],
                ];
                let mode = match s.kind {
                    ShadingKind::Super => 1,
                    ShadingKind::Multi => 2,
                    ShadingKind::Water => 3,
                    ShadingKind::Tree if s.trunk => 6,
                    ShadingKind::Tree => 4,
                    ShadingKind::Glass => 5,
                };
                let top = s.top.unwrap_or([-1.0, 0.0, 0.0]);
                let mat_u = MatUniforms {
                    xf,
                    xo,
                    mc,
                    inv,
                    swizzle: swz,
                    top_f0: [top[0], top[1], top[2], s.reflectance],
                    power_cut: [s.specular_power, s.alpha_test, 0.0, 0.0],
                    mode_tex: [mode, has_base as i32, s.one_sided as i32, 0],
                };
                let (uniform_buf, bind_group, shadow_bind_group) = create_mat_uniforms(&mat_u, map_views);
                MatGpu { mode, blend: s.blend, bind_group, shadow_bind_group, _uniform_buf: uniform_buf }
            });

            // Default (mode = 0 or water mode = 3) bind group when `mat` is None or pass == PASS_WATER.
            let pass = if m.water || mat.as_ref().is_some_and(|x| x.mode == 3) {
                PASS_WATER
            } else if m.decal {
                PASS_DECAL
            } else if mat.as_ref().is_some_and(|x| x.blend != Blend::Opaque) {
                PASS_BLEND
            } else {
                PASS_OPAQUE
            };
            batch_pass.push(pass);

            let base_view = base_slot.map_or(&gpu.fallback_gray.view, |b| &b.0.view);
            let mut def_views: [&wgpu::TextureView; 15] = [&gpu.fallback_gray.view; 15];
            def_views[0] = base_view;
            let mut def_inv = [[0.0f32; 4]; 15];
            let mut def_swz = default_identity_swz;
            if let Some((_, flip, s_arr)) = base_slot {
                def_inv[0] = *flip;
                def_swz[0] = *s_arr;
            }
            let def_mode = if pass == PASS_WATER { 3 } else { 0 };
            let def_u = MatUniforms {
                xf: [[0.0; 4]; 15],
                xo: [[0.0; 4]; 15],
                mc: [[0.0; 4]; 5],
                inv: def_inv,
                swizzle: def_swz,
                top_f0: [-1.0, 0.0, 0.0, 0.0],
                power_cut: [0.0, 0.0, 0.0, 0.0],
                mode_tex: [def_mode, has_base as i32, 0, 0],
            };
            let (_def_ubuf, def_bg, def_shadow_bg) = create_mat_uniforms(&def_u, def_views);
            batches.push((*f, *c, has_base, def_bg, def_shadow_bg, mat));
        }

        let passes = batch_pass.iter().fold(0, |a, b| a | b);
        let decal_lift = if m.decal {
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for v in m.vertices.chunks_exact(10) {
                lo = [lo[0].min(v[0]), lo[1].min(v[2])];
                hi = [hi[0].max(v[0]), hi[1].max(v[2])];
            }
            let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(0.0);
            0.04 * (1.0 - (size / 30.0).clamp(0.0, 1.0))
        } else {
            0.0
        };

        // Build closed vertical triangular prisms for C1 terrain-depth projection on conforming
        // road and ground-decal meshes. Every face winds CCW from outside in left-handed space
        // (inward cross product), so `CullMode::Front` draws back faces cleanly even when the
        // camera is inside the prism volume.
        let mut prism_vbo = None;
        let mut prism_ebo = None;
        let mut prism_batches: Vec<(u32, u32)> = Vec::new();
        let mut prism_bytes = 0usize;
        if m.conform && !m.water {
            let (pv, pi, pb) = build_prism_geometry(&m.vertices, &m.indices, &batches);
            if !pi.is_empty() {
                let pv_bytes = bytemuck::cast_slice::<f32, u8>(&pv);
                let pi_bytes = bytemuck::cast_slice::<u32, u8>(&pi);
                let vb = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("prism_vbo"),
                    size: pv_bytes.len().max(4) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&vb, 0, pv_bytes);
                let ib = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("prism_ebo"),
                    size: pi_bytes.len().max(4) as u64,
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&ib, 0, pi_bytes);
                prism_bytes = bytes_taken(pv_bytes.len()) + bytes_taken(pi_bytes.len());
                prism_vbo = Some(vb);
                prism_ebo = Some(ib);
                prism_batches = pb;
            }
        }

        for name in &held {
            if let Some(u) = gpu.shared_use.get_mut(name) {
                u.0 += 1;
            }
        }
        let size = bytes_taken(m.vertices.len() * 4) + bytes_taken(m.indices.len() * 4) + prism_bytes;
        gpu.gpu_bytes += size;
        gpu.models.insert(
            m.key,
            Model {
                vbo,
                ebo,
                batches,
                batch_pass,
                prism_vbo,
                prism_ebo,
                prism_batches,
                passes,
                triangles,
                conform: m.conform,
                decal: m.decal,
                road: m.road,
                decal_lift,
                water: m.water,
                water_look: m.water_look,
                textures: held,
                bytes: size,
                used: now,
            },
        );
    }

    fn touch(&mut self, groups: &[((u32, u8), u32, u32)]) {
        let now = self.now();
        if let Some(gpu) = &mut self.gpu {
            for (key, _, _) in groups {
                if let Some(m) = gpu.models.get_mut(key) {
                    m.used = now;
                }
            }
        }
    }

    fn trim(&mut self) {
        const KEEP_SECONDS: f32 = 20.0;
        const MODELS_AT_ONCE: usize = 48;
        let now = self.now();
        let Some(gpu) = &mut self.gpu else { return };
        let budget = if self.model_memory > 0 { self.model_memory } else { gpu.gpu_auto };
        if now - gpu.last_trim < 0.5 || budget == 0 || gpu.gpu_bytes <= budget {
            return;
        }
        gpu.last_trim = now;
        let goal = budget / 10 * 9;
        let mut old: Vec<((u32, u8), f32)> = gpu
            .models
            .iter()
            .filter(|(_, m)| now - m.used > KEEP_SECONDS)
            .map(|(k, m)| (*k, m.used))
            .collect();
        old.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (key, _) in old.into_iter().take(MODELS_AT_ONCE) {
            if gpu.gpu_bytes <= goal {
                break;
            }
            self.model_tris.remove(&key);
            let Some(m) = gpu.models.remove(&key) else { continue };
            gpu.gpu_bytes = gpu.gpu_bytes.saturating_sub(m.bytes);
            for name in &m.textures {
                let Some(u) = gpu.shared_use.get_mut(name) else { continue };
                u.0 = u.0.saturating_sub(1);
                if u.0 == 0 {
                    let size = u.1;
                    gpu.shared_use.remove(name);
                    gpu.shared.remove(name);
                    gpu.gpu_bytes = gpu.gpu_bytes.saturating_sub(size);
                }
            }
            if !gpu.models.keys().any(|&(mid, _)| mid == key.0) {
                self.occluders.remove(&key.0);
            }
            gpu.evictions_total += 1;
            self.evicted.push(key);
        }
    }

    fn prepare_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_format: wgpu::TextureFormat,
        f: &Frame,
        vp_size: [u32; 2],
    ) -> Option<(Arc<wgpu::RenderPipeline>, wgpu::BindGroup)> {
        let view_started = std::time::Instant::now();
        self.process_uploads(device, queue, encoder, target_format);
        self.touch(&f.objects.groups);
        self.touch(&f.objects.preview_groups);
        for cg in &f.objects.shadow_cascade_groups {
            self.touch(cg);
        }
        self.trim();

        let gpu = self.gpu.as_mut()?;
        if gpu.height.is_none() || gpu.mask.is_none() {
            return None;
        }

        let mut stats = Stats { models: gpu.models.len() as u32, ..Default::default() };
        let range: [[f32; 4]; 5] = std::array::from_fn(|i| [
            f.ranges[i * 4],
            f.ranges[i * 4 + 1],
            f.ranges[i * 4 + 2],
            f.ranges[i * 4 + 3],
        ]);

        // 1. Reallocate 3-cascade CSM shadow map if needed and refresh scene bind groups.
        let has_any_shadow_group = f.objects.shadow_cascade_groups.iter().any(|g| !g.is_empty());
        let active_csm = f.shadows.filter(|_| !f.patches.is_empty() || has_any_shadow_group);
        gpu.shadow_valid = false;
        let shadow_realloc = if active_csm.is_some() {
            let shadow_size = if self.shadow_size >= 512 {
                ((self.shadow_size as u32) / 2).clamp(1024, gpu.max_tex.min(2048))
            } else {
                2048
            };
            let need_realloc = gpu.shadow_alloc != shadow_size || gpu.shadow_map.is_none();
            if need_realloc {
                let sm = Tex2d::empty(
                    device,
                    "shadow_map_csm",
                    shadow_size,
                    shadow_size,
                    wgpu::TextureFormat::Depth32Float,
                    wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    1,
                    3,
                );
                let layer_views: [wgpu::TextureView; 3] = std::array::from_fn(|i| {
                    sm.tex.create_view(&wgpu::TextureViewDescriptor {
                        label: Some("shadow_layer_view"),
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: i as u32,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                });
                gpu.shadow_map = Some(sm);
                gpu.shadow_layer_views = Some(layer_views);
                gpu.shadow_alloc = shadow_size;
                gpu.terrain_tex_bg = None;
                gpu.mesh_tex_bg = None;
                gpu.scene_tex_rev = gpu.scene_tex_rev.wrapping_add(1);
            }
            need_realloc
        } else {
            false
        };
        gpu.ensure_scene_bind_groups(device);

        let view_gpu = gpu.views.entry(f.viewport_key).or_insert_with(|| {
            ViewGpu::new(device, queue, &gpu.layouts, &gpu.samplers)
        });

        // Upload terrain patch instances before CSM so terrain can cast self-shadows into all cascades.
        grow_buffer(
            device,
            queue,
            &mut view_gpu.patch_instances,
            "patch_instances",
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&f.patches),
            64,
        );

        // Draw 3-cascade CSM shadow passes (terrain + shadow-casting objects).
        let has_walk_shadows = f
            .objects
            .preview_groups
            .iter()
            .any(|&(key, _, count)| count > 0 && key.0 >= crate::walk_mode::WALK_CHAR_BASE);
        if !f.objects.preview_groups.is_empty() {
            grow_buffer(
                device,
                queue,
                &mut view_gpu.preview_instances,
                "preview_instances",
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&f.objects.preview_instances),
                64,
            );
        }

        let mut csm_lights_wgpu = [[0.0f32; 16]; 3];
        let mut csm_splits = [0.0f32; 4];
        let mut csm_biases = [0.0f32; 4];
        if let Some(csm) = active_csm {
            for ci in 0..3 {
                csm_lights_wgpu[ci] = gl_to_wgpu_z(csm.matrices[ci]);
            }
            csm_splits = [csm.splits[0], csm.splits[1], csm.splits[2], 0.0];
            csm_biases = [csm.biases[0], csm.biases[1], csm.biases[2], 0.0];

            let shadow_sig = (Arc::as_ptr(&f.objects.shadow_cascades[0]) as usize)
                ^ (Arc::as_ptr(&f.objects.shadow_cascades[1]) as usize).rotate_left(17)
                ^ (Arc::as_ptr(&f.objects.shadow_cascades[2]) as usize).rotate_left(33);
            if shadow_realloc || has_walk_shadows || gpu.shadow_drawn != Some(shadow_sig) || gpu.shadow_light != Some(csm.matrices) {
                gpu.shadow_light = Some(csm.matrices);
                gpu.shadow_drawn = Some(shadow_sig);
                for ci in 0..3 {
                    let casc = &f.objects.shadow_cascades[ci];
                    if !casc.is_empty() {
                        let ptr = Arc::as_ptr(casc) as usize;
                        let recreated = grow_buffer(
                            device,
                            queue,
                            &mut view_gpu.shadow_instances[ci],
                            match ci { 0 => "shadow_instances_0", 1 => "shadow_instances_1", _ => "shadow_instances_2" },
                            wgpu::BufferUsages::VERTEX,
                            if view_gpu.shadow_uploaded[ci] != Some(ptr) {
                                bytemuck::cast_slice(casc)
                            } else {
                                &[]
                            },
                            64,
                        );
                        if recreated {
                            queue.write_buffer(
                                view_gpu.shadow_instances[ci].as_ref().unwrap(),
                                0,
                                bytemuck::cast_slice(casc),
                            );
                        }
                        view_gpu.shadow_uploaded[ci] = Some(ptr);
                    }
                }
                for ci in 0..3 {
                    let ts_u = TerrainShadowUniforms {
                        vp: csm_lights_wgpu[ci],
                        eye_cell: [f.view.eye[0], f.view.eye[1], f.view.eye[2], gpu.cell],
                        size_pad: [gpu.size[0], gpu.size[1], 0.0, 0.0],
                        range,
                    };
                    queue.write_buffer(&view_gpu.terrain_shadow_u[ci], 0, bytemuck::bytes_of(&ts_u));
                    let sh_u = MeshFrameUniforms {
                        vp: csm_lights_wgpu[ci],
                        inv_vp: [0.0; 16],
                        lights: csm_lights_wgpu,
                        csm_splits,
                        csm_biases,
                        cam_cell: [0.0, 0.0, 0.0, gpu.cell],
                        eye_exp: [f.view.eye[0], f.view.eye[1], f.view.eye[2], 1.0],
                        sun_fog: [0.0; 4],
                        sun_col_haze: [0.0; 4],
                        amb_haze: [0.0; 4],
                        gnd_vw: [0.0; 4],
                        bidirect_vh: [0.0; 4],
                        water_deep_fog: [0.0; 4],
                        foam_col_fog: [0.0; 4],
                        size_time_bias: [gpu.size[0], gpu.size[1], f.time, csm.biases[ci]],
                        wave0: [0.0; 4],
                        wave1: [0.0; 4],
                        flags: [0; 4],
                        fog_color: PLAIN_FOG,
                        fog_sun_color: [0.0; 4],
                    };
                    queue.write_buffer(&view_gpu.shadow_frame_u[ci], 0, bytemuck::bytes_of(&sh_u));
                }
                if let Some(layer_views) = &gpu.shadow_layer_views {
                    let ts_tex_bg = gpu.terrain_shadow_tex_bg.as_ref().unwrap();
                    for ci in 0..3 {
                        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("csm_shadow_pass"),
                            color_attachments: &[],
                            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                                view: &layer_views[ci],
                                depth_ops: Some(wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(1.0),
                                    store: wgpu::StoreOp::Store,
                                }),
                                stencil_ops: None,
                            }),
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });
                        // Terrain self-shadowing into CSM cascade.
                        if !f.patches.is_empty() {
                            if let Some(patch_inst) = &view_gpu.patch_instances {
                                pass.set_pipeline(&gpu.pipelines.terrain_shadow);
                                pass.set_bind_group(0, &view_gpu.terrain_shadow_bgs[ci], &[]);
                                pass.set_bind_group(1, ts_tex_bg, &[]);
                                pass.set_vertex_buffer(0, gpu.patch_vbo.slice(..));
                                pass.set_vertex_buffer(1, patch_inst.slice(..));
                                pass.set_index_buffer(gpu.patch_ebo.slice(..), wgpu::IndexFormat::Uint32);
                                pass.draw_indexed(0..gpu.patch_index_count, 0, 0..f.patches.len() as u32);
                                stats.shadow_draw_calls += 1;
                                stats.shadow_triangles += (f.patches.len() as u64) * (gpu.patch_index_count as u64 / 3);
                            }
                        }
                        // Shadow-casting objects into CSM cascade (per-cascade culled list).
                        let casc_groups = &f.objects.shadow_cascade_groups[ci];
                        if !casc_groups.is_empty() {
                            if let Some(inst_buf) = &view_gpu.shadow_instances[ci] {
                                pass.set_pipeline(&gpu.pipelines.shadow);
                                pass.set_bind_group(0, &view_gpu.shadow_frame_bgs[ci], &[]);
                                pass.set_vertex_buffer(1, inst_buf.slice(..));
                                for &(key, first, count) in casc_groups.iter() {
                                    if count == 0 {
                                        continue;
                                    }
                                    let Some(m) = gpu.models.get(&key).filter(|m| {
                                        !m.water && !m.conform && !m.decal && (m.passes & (PASS_OPAQUE | PASS_DECAL)) != 0
                                    }) else {
                                        continue;
                                    };
                                    pass.set_vertex_buffer(0, m.vbo.slice(..));
                                    pass.set_index_buffer(m.ebo.slice(..), wgpu::IndexFormat::Uint32);
                                    for ((start, n, _has_tex, _def_bg, def_shadow_bg, mat), bpass) in
                                        m.batches.iter().zip(&m.batch_pass)
                                    {
                                        if *bpass != PASS_OPAQUE && *bpass != PASS_DECAL || *n == 0 {
                                            continue;
                                        }
                                        let sbg = mat.as_ref().map_or(def_shadow_bg, |mt| &mt.shadow_bind_group);
                                        pass.set_bind_group(1, sbg, &[]);
                                        pass.draw_indexed(*start..(*start + *n), 0, first..(first + count));
                                        stats.shadow_draw_calls += 1;
                                        stats.shadow_triangles += (*n as u64 / 3) * count as u64;
                                    }
                                }
                            }
                        }
                        // Dynamic walk-mode character & open door shadows into CSM cascade.
                        if !f.objects.preview_groups.is_empty() {
                            if let Some(inst_buf) = &view_gpu.preview_instances {
                                pass.set_pipeline(&gpu.pipelines.shadow);
                                pass.set_bind_group(0, &view_gpu.shadow_frame_bgs[ci], &[]);
                                pass.set_vertex_buffer(1, inst_buf.slice(..));
                                for &(key, first, count) in f.objects.preview_groups.iter() {
                                    if count == 0 || key.0 < crate::walk_mode::WALK_CHAR_BASE {
                                        continue;
                                    }
                                    let Some(m) = gpu.models.get(&key).filter(|m| {
                                        !m.water && !m.conform && !m.decal && (m.passes & (PASS_OPAQUE | PASS_DECAL)) != 0
                                    }) else {
                                        continue;
                                    };
                                    pass.set_vertex_buffer(0, m.vbo.slice(..));
                                    pass.set_index_buffer(m.ebo.slice(..), wgpu::IndexFormat::Uint32);
                                    for ((start, n, _has_tex, _def_bg, def_shadow_bg, mat), bpass) in
                                        m.batches.iter().zip(&m.batch_pass)
                                    {
                                        if *bpass != PASS_OPAQUE && *bpass != PASS_DECAL || *n == 0 {
                                            continue;
                                        }
                                        let sbg = mat.as_ref().map_or(def_shadow_bg, |mt| &mt.shadow_bind_group);
                                        pass.set_bind_group(1, sbg, &[]);
                                        pass.draw_indexed(*start..(*start + *n), 0, first..(first + count));
                                        stats.shadow_draw_calls += 1;
                                        stats.shadow_triangles += (*n as u64 / 3) * count as u64;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            gpu.shadow_valid = gpu.shadow_map.is_some();
        }

        // 2. Ensure main offscreen HDR Target (`Rgba16Float` + `Depth32Float` + `terrain_depth`).
        let scale = match f.smoothing {
            2 => 1.5f32,
            3 => 2.0f32,
            _ => 1.0f32,
        };
        let tw = ((vp_size[0] as f32 * scale) as u32).clamp(1, gpu.max_tex.max(1));
        let th = ((vp_size[1] as f32 * scale) as u32).clamp(1, gpu.max_tex.max(1));
        ensure_target(device, &mut view_gpu.target, [tw, th]);

        // Eye-relative clip matrices (plus exact inverse for C1 road depth projection & HBAO+).
        let eye_mats = eye_relative_wgpu(&f.view.vp, f.view.eye);
        let (vp, inv_vp, cam) = match eye_mats {
            Some((m, inv)) => (m, inv, f.view.eye),
            None => (gl_to_wgpu_z(f.view.vp), [
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ], [0.0; 3]),
        };
        let mc = &f.map_config;
        let l = &f.lighting;
        let mode = f.shading as i32;
        let is_lit = f.shading.drawn() == Shading::Lit;
        let has_shadow = (active_csm.is_some() && gpu.shadow_valid) as i32;
        let has_env = (mc.use_env_texture && gpu.env_tex.is_some()) as i32;
        let has_atmo = (mc.use_atmosphere_texture && gpu.atmosphere_tex.is_some()) as i32;
        let fog_color = mc.fog_color();
        let fog_sun_color = mc.fog_sun_color();

        // Upload SkyUniforms.
        let v = &f.view;
        let sky_u = SkyUniforms {
            f_exp: [v.forward[0], v.forward[1], v.forward[2], l.exposure],
            r_time: [v.right[0], v.right[1], v.right[2], f.time],
            u_stars: [v.up[0], v.up[1], v.up[2], mc.stars_intensity],
            sun_overcast: [l.sun[0], l.sun[1], l.sun[2], mc.overcast],
            t_flags: [
                v.tan_half_fov * v.aspect,
                v.tan_half_fov,
                has_atmo as f32,
                has_env as f32,
            ],
            ..SkyUniforms::of(mc.sky.as_ref(), &gpu.sky_pictures, f.time)
        };
        queue.write_buffer(&view_gpu.sky_u, 0, bytemuck::bytes_of(&sky_u));

        // Upload TerrainUniforms.
        let mid_active = (mc.use_mid_detail && gpu.mid_detail_tex.is_some()) as i32;
        let tnorm_active = (mc.use_terrain_normal && gpu.terrain_normal_tex.is_some()) as i32;
        let brush_vec = match f.brush {
            Some(b) => [b.x, b.z, b.radius, b.falloff],
            None => [0.0; 4],
        };
        let brush_col = match f.brush {
            Some(b) => [b.color[0], b.color[1], b.color[2], 1.0],
            None => [0.0; 4],
        };
        let brush_shape = f.brush.map_or(0, |b| b.shape);
        let terrain_u = TerrainUniforms {
            vp,
            lights: csm_lights_wgpu,
            csm_splits,
            csm_biases,
            cam_cell: [cam[0], cam[1], cam[2], gpu.cell],
            eye_world: [v.eye[0], v.eye[1], v.eye[2], f.world],
            sun_fog: [l.sun[0], l.sun[1], l.sun[2], l.fog],
            sun_col_haze: [l.sun_color[0], l.sun_color[1], l.sun_color[2], mc.haze_dist_coef],
            amb_haze: [l.ambient[0], l.ambient[1], l.ambient[2], mc.haze_fog_coef],
            gnd_col: [l.ground_reflection[0], l.ground_reflection[1], l.ground_reflection[2], 0.0],
            bidirect_col: [l.bidirect[0], l.bidirect[1], l.bidirect[2], 0.0],
            size_mask: [gpu.size[0], gpu.size[1], gpu.mask_size[0], gpu.mask_size[1]],
            detail_rect: gpu.detail_rect,
            brush: brush_vec,
            brush_color: brush_col,
            grid: f.grid,
            height_sea: [f.height_range[0], f.height_range[1], f.sea, f.tide],
            params0: [f.sea_waves, f.time, l.exposure, 0.0],
            params1: [f.surface_range, mc.full_detail_dist, f.parallax, f.blend_sharp],
            params2: [f.tile, mc.sat_norm_start, mc.sat_norm_end, mc.terrain_norm_power],
            params3: [mc.ocean.wet_floor, mc.vol_fog_offset, f.sea, 0.0],
            flags0: [
                mode,
                v.ortho as i32,
                gpu.has_sat as i32,
                (f.show_water && f.height_range[0] < f.sea + f.tide + f.sea_waves) as i32,
            ],
            flags1: [has_shadow, mc.height_blending as i32, mc.bicubic as i32, f.game as i32],
            flags2: [f.pixels as i32, brush_shape, gpu.holes.is_some() as i32, gpu.flow.is_some() as i32],
            flags3: [
                gpu.density.is_some() as i32,
                if gpu.overlay.is_some() { 2 } else { (f.loot_heat && gpu.loot_heat.is_some()) as i32 },
                mid_active,
                tnorm_active,
            ],
            range,
            fog_color,
            fog_sun_color,
        };
        queue.write_buffer(&view_gpu.terrain_u, 0, bytemuck::bytes_of(&terrain_u));

        // Upload OutsideUniforms if used.
        let draw_outside = mc.outside_enabled && matches!(f.shading, Shading::Lit | Shading::Satellite);
        if draw_outside {
            let outside_u = OutsideUniforms {
                vp,
                cam_cell: [cam[0], cam[1], cam[2], gpu.cell],
                eye_world: [v.eye[0], v.eye[1], v.eye[2], f.world],
                sun_fog: [l.sun[0], l.sun[1], l.sun[2], l.fog],
                sun_col_haze: [l.sun_color[0], l.sun_color[1], l.sun_color[2], mc.haze_dist_coef],
                amb_haze: [l.ambient[0], l.ambient[1], l.ambient[2], mc.haze_fog_coef],
                gnd_col: [l.ground_reflection[0], l.ground_reflection[1], l.ground_reflection[2], 0.0],
                bidirect_col: [l.bidirect[0], l.bidirect[1], l.bidirect[2], 0.0],
                size_fog: [gpu.size[0], gpu.size[1], mc.vol_fog_offset, f.sea],
                params0: [l.exposure, f.tile, f.surface_range, mc.full_detail_dist],
                params1: [f.sea, f.tide, f.sea_waves, f.time],
                params2: [mc.ocean.wet_floor, mc.outside_synth as i32 as f32, f.show_water as i32 as f32, v.ortho as i32 as f32],
                flags: [
                    mode,
                    gpu.outside_sat_tex.is_some() as i32,
                    gpu.outside_tex.is_some() as i32,
                    gpu.outside_nopx_tex.is_some() as i32,
                ],
                fog_color,
                fog_sun_color,
            };
            queue.write_buffer(&view_gpu.outside_u, 0, bytemuck::bytes_of(&outside_u));
        }

        // Upload MeshFrameUniforms + instance buffers + dynamic draw uniforms.
        let mesh_frame_u = MeshFrameUniforms {
            vp,
            inv_vp,
            lights: csm_lights_wgpu,
            csm_splits,
            csm_biases,
            cam_cell: [cam[0], cam[1], cam[2], gpu.cell],
            eye_exp: [v.eye[0], v.eye[1], v.eye[2], l.exposure],
            sun_fog: [l.sun[0], l.sun[1], l.sun[2], l.fog],
            sun_col_haze: [l.sun_color[0], l.sun_color[1], l.sun_color[2], mc.haze_dist_coef],
            amb_haze: [l.ambient[0], l.ambient[1], l.ambient[2], mc.haze_fog_coef],
            gnd_vw: [l.ground_reflection[0], l.ground_reflection[1], l.ground_reflection[2], tw as f32],
            bidirect_vh: [l.bidirect[0], l.bidirect[1], l.bidirect[2], th as f32],
            water_deep_fog: [mc.ocean.deep_color[0], mc.ocean.deep_color[1], mc.ocean.deep_color[2], mc.vol_fog_offset],
            foam_col_fog: [mc.ocean.foam_color[0], mc.ocean.foam_color[1], mc.ocean.foam_color[2], f.sea],
            size_time_bias: [gpu.size[0], gpu.size[1], f.time, 0.0],
            wave0: [mc.wave_amplitude, mc.wave_frequency, mc.wave_persistence, mc.ocean.sun_power],
            wave1: [mc.ocean.sun_influence, mc.ocean.grey_modifier, mc.overcast, 0.0],
            flags: [v.ortho as i32, has_shadow, has_env, mc.wave_octaves],
            fog_color,
            fog_sun_color,
        };
        queue.write_buffer(&view_gpu.mesh_frame_u, 0, bytemuck::bytes_of(&mesh_frame_u));

        if !f.objects.groups.is_empty() {
            let ptr = Arc::as_ptr(&f.objects.instances) as usize;
            let recreated = grow_buffer(
                device,
                queue,
                &mut view_gpu.mesh_instances,
                "mesh_instances",
                wgpu::BufferUsages::VERTEX,
                if view_gpu.instances_uploaded != Some(ptr) {
                    bytemuck::cast_slice(&f.objects.instances)
                } else {
                    &[]
                },
                64,
            );
            if recreated {
                queue.write_buffer(
                    view_gpu.mesh_instances.as_ref().unwrap(),
                    0,
                    bytemuck::cast_slice(&f.objects.instances),
                );
            }
            view_gpu.instances_uploaded = Some(ptr);
        }

        // Combined boxes buffer (`boxes` followed by `preview_boxes`).
        let box_count = (f.objects.boxes.len() / 16) as u32;
        let preview_box_count = (f.objects.preview_boxes.len() / 16) as u32;
        let total_boxes = box_count + preview_box_count;
        if total_boxes > 0 {
            let mut combined = Vec::with_capacity(f.objects.boxes.len() + f.objects.preview_boxes.len());
            combined.extend_from_slice(&f.objects.boxes);
            combined.extend_from_slice(&f.objects.preview_boxes);
            grow_buffer(
                device,
                queue,
                &mut view_gpu.box_instances,
                "box_instances",
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&combined),
                64,
            );
        }

        // Impostors buffer & uniform.
        if !f.objects.impostors.is_empty() {
            grow_buffer(
                device,
                queue,
                &mut view_gpu.impostor_instances,
                "impostor_instances",
                wgpu::BufferUsages::VERTEX,
                bytemuck::cast_slice(&f.objects.impostors),
                64,
            );
            let imp_u = ImpostorUniforms {
                vp,
                cam_fog: [cam[0], cam[1], cam[2], l.fog],
                right_haze: [v.right[0], v.right[1], v.right[2], mc.haze_dist_coef],
                eye_haze: [v.eye[0], v.eye[1], v.eye[2], mc.haze_fog_coef],
                sun_col_vol: [l.sun_color[0], l.sun_color[1], l.sun_color[2], mc.vol_fog_offset],
                amb_sea: [l.ambient[0], l.ambient[1], l.ambient[2], f.sea],
                gnd_exp: [l.ground_reflection[0], l.ground_reflection[1], l.ground_reflection[2], l.exposure],
                sun_dir: [l.sun[0], l.sun[1], l.sun[2], 0.0],
                fog_color,
                fog_sun_color,
            };
            queue.write_buffer(&view_gpu.impostor_u, 0, bytemuck::bytes_of(&imp_u));
        }

        // Water (sea).
        let sea_reach = f.world * 4.0;
        let draw_sea = f.show_water
            && !matches!(f.shading, Shading::Mask | Shading::Height | Shading::Slope | Shading::Flow | Shading::Density)
            && !box_outside(
                &v.planes(),
                [v.eye[0] - sea_reach, (f.sea + f.tide) - (mc.wave_amplitude.abs() * 2.5 + 2.0), v.eye[2] - sea_reach],
                [v.eye[0] + sea_reach, (f.sea + f.tide) + (mc.wave_amplitude.abs() * 2.5 + 2.0), v.eye[2] + sea_reach],
            );
        if draw_sea {
            let water_u = WaterUniforms {
                vp,
                cam_cell: [cam[0], cam[1], cam[2], gpu.cell],
                eye_sea: [v.eye[0], v.eye[1], v.eye[2], f.sea],
                sun_fog: [l.sun[0], l.sun[1], l.sun[2], l.fog],
                sun_col_haze: [l.sun_color[0], l.sun_color[1], l.sun_color[2], mc.haze_dist_coef],
                amb_haze: [l.ambient[0], l.ambient[1], l.ambient[2], mc.haze_fog_coef],
                water_deep_fog: [mc.ocean.deep_color[0], mc.ocean.deep_color[1], mc.ocean.deep_color[2], mc.vol_fog_offset],
                foam_col_fog: [mc.ocean.foam_color[0], mc.ocean.foam_color[1], mc.ocean.foam_color[2], f.sea],
                water_col_exp: [mc.ocean.color[0], mc.ocean.color[1], mc.ocean.color[2], l.exposure],
                size_tide_waves: [gpu.size[0], gpu.size[1], f.tide, f.sea_waves],
                wave0: [f.time, sea_reach, mc.wave_amplitude, mc.wave_frequency],
                wave1: [mc.wave_persistence, mc.ocean.sun_power, mc.ocean.sun_influence, mc.ocean.grey_modifier],
                wave2: [mc.ocean.extinction, mc.ocean.foam_power, mc.ocean.normal_power, mc.overcast],
                flags: [mc.wave_octaves, v.ortho as i32, 0, 0],
                fog_color,
                fog_sun_color,
            };
            queue.write_buffer(&view_gpu.water_u, 0, bytemuck::bytes_of(&water_u));
        }

        // Resolve mesh groups and build (or reuse cached) dynamic draw uniform indices.
        enum InstKind { Main, Preview }
        struct ResolvedDraw<'a> {
            m: &'a Model,
            kind: InstKind,
            first: u32,
            count: u32,
            draw_u_idx_by_pass: [u32; 4], // 0: opaque, 1: decal, 2: blend, 3: water
        }
        let main_groups_ptr = Arc::as_ptr(&f.objects.groups) as usize;
        let can_reuse_draw_u = f.objects.preview_groups.is_empty()
            && view_gpu.draw_u_buf.is_some()
            && view_gpu.draw_u_bg.is_some()
            && view_gpu.draw_u_key == Some(main_groups_ptr)
            && view_gpu.draw_u_slots.len() == f.objects.groups.len();
        let mut resolved: Vec<ResolvedDraw> = Vec::with_capacity(f.objects.groups.len() + f.objects.preview_groups.len());
        if can_reuse_draw_u {
            for (i, &(key, first, count)) in f.objects.groups.iter().enumerate() {
                if count == 0 {
                    continue;
                }
                let Some(m) = gpu.models.get(&key) else { continue };
                stats.triangles += m.triangles as u64 * count as u64;
                stats.mesh_instances += count;
                resolved.push(ResolvedDraw {
                    m,
                    kind: InstKind::Main,
                    first,
                    count,
                    draw_u_idx_by_pass: view_gpu.draw_u_slots[i],
                });
            }
        } else {
            let mut draw_uniforms: Vec<MeshDrawUniforms> = vec![
                MeshDrawUniforms {
                    pond_body: [0.0; 4],
                    pond_fx_alpha_clip: [0.0, 0.0, 1.0, 1e9],
                    flags: [0.0, 0.0, 0.0, 0.0],
                    _pad: [0.0; 52],
                },
                MeshDrawUniforms {
                    pond_body: [0.0; 4],
                    pond_fx_alpha_clip: [0.0, 0.0, 0.55, 1e9],
                    flags: [0.0, 0.0, 0.0, 0.0],
                    _pad: [0.0; 52],
                },
            ];
            let mut new_slots: Vec<[u32; 4]> = Vec::with_capacity(f.objects.groups.len());
            let mut push_group = |key: (u32, u8), first: u32, count: u32, kind: InstKind, record_slot: bool| {
                if count == 0 {
                    if record_slot { new_slots.push([0; 4]); }
                    return;
                }
                let Some(m) = gpu.models.get(&key) else {
                    if record_slot { new_slots.push([0; 4]); }
                    return;
                };
                stats.triangles += m.triangles as u64 * count as u64;
                stats.mesh_instances += count;

                let conform = if m.decal && m.conform { 2.0 } else if m.conform { 1.0 } else { 0.0 };
                let lk = m.water_look;
                let mut add_u = |pond: bool, decal: bool| -> u32 {
                    let idx = draw_uniforms.len() as u32;
                    draw_uniforms.push(MeshDrawUniforms {
                        pond_body: if pond { [lk.body[0], lk.body[1], lk.body[2], lk.clear] } else { [0.0; 4] },
                        pond_fx_alpha_clip: [if pond { lk.wave } else { 0.0 }, if pond { lk.tex_blend } else { 0.0 }, 1.0, 1e9],
                        flags: [m.decal_lift, conform, decal as i32 as f32, 0.0],
                        _pad: [0.0; 52],
                    });
                    idx
                };
                let u_op = if m.passes & PASS_OPAQUE != 0 { add_u(false, false) } else { 0 };
                let u_dec = if m.passes & PASS_DECAL != 0 { add_u(false, true) } else { 0 };
                let u_bl = if m.passes & PASS_BLEND != 0 { add_u(false, true) } else { 0 };
                let u_wa = if m.passes & PASS_WATER != 0 { add_u(true, false) } else { 0 };
                let slots = [u_op, u_dec, u_bl, u_wa];
                if record_slot {
                    new_slots.push(slots);
                }
                resolved.push(ResolvedDraw { m, kind, first, count, draw_u_idx_by_pass: slots });
            };
            for &(key, first, count) in f.objects.groups.iter() {
                push_group(key, first, count, InstKind::Main, true);
            }
            for &(key, first, count) in f.objects.preview_groups.iter() {
                push_group(key, first, count, InstKind::Preview, false);
            }

            if grow_buffer(
                device,
                queue,
                &mut view_gpu.draw_u_buf,
                "draw_uniforms",
                wgpu::BufferUsages::UNIFORM,
                bytemuck::cast_slice(&draw_uniforms),
                256 * 2,
            ) || view_gpu.draw_u_bg.is_none()
            {
                view_gpu.draw_u_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("mesh_draw_bg"),
                    layout: &gpu.layouts.mesh_draw,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: view_gpu.draw_u_buf.as_ref().unwrap(),
                            offset: 0,
                            size: NonZeroU64::new(std::mem::size_of::<MeshDrawUniforms>() as u64),
                        }),
                    }],
                }));
            }
            if f.objects.preview_groups.is_empty() {
                view_gpu.draw_u_key = Some(main_groups_ptr);
                view_gpu.draw_u_slots = new_slots;
            } else {
                view_gpu.draw_u_key = None;
            }
        }

        // Ensure view frame bind groups exist.
        ensure_view_frame_bgs(
            device,
            view_gpu,
            &gpu.layouts,
            &gpu.samplers,
            &gpu.impostors,
            gpu.atmosphere_tex.as_ref().unwrap_or(&gpu.fallback_gray),
            gpu.env_tex.as_ref().unwrap_or(&gpu.fallback_gray),
            &gpu.sky_pictures,
            f.map_config.sky.as_ref().map(|s| &s.pictures),
        );

        let use_c1_roads = f.project_roads
            && !f.wireframe
            && eye_mats.is_some()
            && resolved.iter().any(|r| r.m.conform && r.m.prism_vbo.is_some());

        // Ensure `road_tex_bg` for C1 road projection when needed.
        if use_c1_roads {
            let t_size = view_gpu.target.as_ref().unwrap().size;
            let key = (t_size, gpu.scene_tex_rev);
            if view_gpu.road_tex_bg.is_none() || view_gpu.road_tex_key != key {
                let height_view = &gpu.height.as_ref().unwrap_or(&gpu.fallback_height).view;
                let shadow_view = &gpu.shadow_map.as_ref().unwrap_or(&gpu.fallback_shadow).view;
                let env_view = &gpu.env_tex.as_ref().unwrap_or(&gpu.fallback_gray).view;
                let td_view = &view_gpu.target.as_ref().unwrap().terrain_depth_view;
                view_gpu.road_tex_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("road_tex_bg"),
                    layout: &gpu.layouts.road_tex,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(height_view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shadow_view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(env_view) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(td_view) },
                    ],
                }));
                view_gpu.road_tex_key = key;
            }
        }

        // 3A. Pass 1: Sky + Terrain + Outside Terrain into linear HDR target.
        let target = view_gpu.target.as_ref().unwrap();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terrain_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: fog_color[0] as f64,
                            g: fog_color[1] as f64,
                            b: fog_color[2] as f64,
                            a: 0.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // Sky backdrop.
            if !v.ortho {
                pass.set_pipeline(&gpu.pipelines.sky);
                pass.set_bind_group(0, view_gpu.sky_bg.as_ref().unwrap(), &[]);
                pass.draw(0..3, 0..1);
            }

            // Terrain.
            if !f.patches.is_empty() {
                if let Some(patch_inst) = &view_gpu.patch_instances {
                    pass.set_pipeline(if f.wireframe {
                        &gpu.pipelines.terrain_wire
                    } else {
                        &gpu.pipelines.terrain_fill
                    });
                    pass.set_bind_group(0, view_gpu.terrain_frame_bg.as_ref().unwrap(), &[]);
                    pass.set_bind_group(1, gpu.terrain_tex_bg.as_ref().unwrap(), &[]);
                    pass.set_vertex_buffer(0, gpu.patch_vbo.slice(..));
                    pass.set_vertex_buffer(1, patch_inst.slice(..));
                    pass.set_index_buffer(gpu.patch_ebo.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..gpu.patch_index_count, 0, 0..f.patches.len() as u32);
                    stats.patches = f.patches.len() as u32;
                    stats.triangles += (f.patches.len() as u64) * (gpu.patch_index_count as u64 / 3);
                    stats.draw_calls += 1;
                    stats.terrain_draw_calls += 1;
                }
            }

            // Outside terrain skirt.
            if draw_outside {
                pass.set_pipeline(if f.wireframe {
                    &gpu.pipelines.outside_wire
                } else {
                    &gpu.pipelines.outside_fill
                });
                pass.set_bind_group(0, view_gpu.outside_frame_bg.as_ref().unwrap(), &[]);
                pass.set_bind_group(1, gpu.outside_tex_bg.as_ref().unwrap(), &[]);
                pass.set_vertex_buffer(0, gpu.outside_vbo.slice(..));
                pass.set_index_buffer(gpu.outside_ebo.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu.outside_index_count, 0, 0..1);
                stats.triangles += gpu.outside_index_count as u64 / 3;
                stats.draw_calls += 1;
                stats.terrain_draw_calls += 1;
            }
        }

        // 3B. C1 Terrain-Depth Road & Ground-Decal Projection Pass (after terrain, BEFORE 3D objects).
        if use_c1_roads {
            let target = view_gpu.target.as_ref().unwrap();
            encoder.copy_texture_to_texture(
                target.depth.as_image_copy(),
                target.terrain_depth.as_image_copy(),
                wgpu::Extent3d {
                    width: target.size[0],
                    height: target.size[1],
                    depth_or_array_layers: 1,
                },
            );
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("road_project_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let mesh_frame_bg = view_gpu.mesh_frame_bg.as_ref().unwrap();
            let road_tex_bg = view_gpu.road_tex_bg.as_ref().unwrap();
            let draw_u_bg = view_gpu.draw_u_bg.as_ref().unwrap();
            pass.set_pipeline(&gpu.pipelines.road_project);
            pass.set_bind_group(0, mesh_frame_bg, &[]);
            pass.set_bind_group(1, road_tex_bg, &[]);
            // Draw base roads first (`m.road == true`), then ground markings/crosswalks (`m.road == false`).
            for want_road in [true, false] {
                for item in &resolved {
                    if !item.m.conform || item.m.road != want_road {
                        continue;
                    }
                    let (Some(pvbo), Some(pebo)) = (&item.m.prism_vbo, &item.m.prism_ebo) else {
                        continue;
                    };
                    let inst_buf = match item.kind {
                        InstKind::Main => view_gpu.mesh_instances.as_ref().unwrap(),
                        InstKind::Preview => view_gpu.preview_instances.as_ref().unwrap(),
                    };
                    let u_idx = if item.m.passes & PASS_DECAL != 0 {
                        item.draw_u_idx_by_pass[1]
                    } else if item.m.passes & PASS_BLEND != 0 {
                        item.draw_u_idx_by_pass[2]
                    } else {
                        item.draw_u_idx_by_pass[0]
                    };
                    pass.set_bind_group(2, draw_u_bg, &[u_idx * 256]);
                    pass.set_vertex_buffer(0, pvbo.slice(..));
                    pass.set_vertex_buffer(1, inst_buf.slice(..));
                    pass.set_index_buffer(pebo.slice(..), wgpu::IndexFormat::Uint32);
                    for (batch, &(p_start, p_count)) in item.m.batches.iter().zip(&item.m.prism_batches) {
                        if p_count == 0 {
                            continue;
                        }
                        let (_, _, _, def_bg, _, mat) = batch;
                        let mat_bg = mat.as_ref().map_or(def_bg, |mt| &mt.bind_group);
                        pass.set_bind_group(3, mat_bg, &[]);
                        pass.draw_indexed(p_start..(p_start + p_count), 0, item.first..(item.first + item.count));
                        stats.draw_calls += 1;
                        stats.road_draw_calls += 1;
                    }
                }
            }
        }

        // 3C. Pass 2: 3D Objects, Bridges, Placeholders, Impostors, and Ocean Water.
        let target = view_gpu.target.as_ref().unwrap();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("objects_3d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // Objects across ordered passes with state caching to minimize redundant bindings.
            if !resolved.is_empty() {
                let layers = [
                    (PASS_OPAQUE, None, 0usize),
                    (PASS_DECAL, Some(true), 1usize),
                    (PASS_BLEND, Some(true), 2usize),
                    (PASS_DECAL, Some(false), 1usize),
                    (PASS_BLEND, Some(false), 2usize),
                    (PASS_WATER, None, 3usize),
                ];
                let mesh_frame_bg = view_gpu.mesh_frame_bg.as_ref().unwrap();
                let mesh_tex_bg = gpu.mesh_tex_bg.as_ref().unwrap();
                let draw_u_bg = view_gpu.draw_u_bg.as_ref().unwrap();

                // Bind shared frame & scene texture groups once for the entire 3D object pass.
                pass.set_bind_group(0, mesh_frame_bg, &[]);
                pass.set_bind_group(1, mesh_tex_bg, &[]);

                let mut cur_pipe: u8 = u8::MAX;
                let mut cur_inst_kind: u8 = u8::MAX;

                for (layer_pass, roads, pass_slot) in layers {
                    for item in &resolved {
                        // Skip models already rendered in the C1 terrain-projection pass.
                        if use_c1_roads && item.m.conform && item.m.prism_vbo.is_some() {
                            continue;
                        }
                        if item.m.passes & layer_pass == 0 {
                            continue;
                        }
                        if roads.is_some_and(|r| item.m.road != r) {
                            continue;
                        }
                        let kind_id = match item.kind {
                            InstKind::Main => 0u8,
                            InstKind::Preview => 1u8,
                        };
                        let u_idx = item.draw_u_idx_by_pass[pass_slot];
                        let mut model_bound = false;
                        for ((start, n, _has_tex, def_bg, _def_sh_bg, mat), bpass) in
                            item.m.batches.iter().zip(&item.m.batch_pass)
                        {
                            if *bpass != layer_pass || *n == 0 {
                                continue;
                            }
                            let (pipe_id, pipe) = match layer_pass {
                                PASS_OPAQUE => (0u8, &gpu.pipelines.mesh_opaque),
                                PASS_DECAL => (1u8, &gpu.pipelines.mesh_decal),
                                PASS_BLEND => {
                                    if mat.as_ref().is_some_and(|mt| mt.blend == forest_core::model3d::Blend::Add) {
                                        (2u8, &gpu.pipelines.mesh_blend_add)
                                    } else {
                                        (3u8, &gpu.pipelines.mesh_blend_alpha)
                                    }
                                }
                                _ => (4u8, &gpu.pipelines.mesh_water),
                            };
                            if cur_pipe != pipe_id {
                                pass.set_pipeline(pipe);
                                cur_pipe = pipe_id;
                            }
                            if !model_bound {
                                pass.set_bind_group(2, draw_u_bg, &[u_idx * 256]);
                                pass.set_vertex_buffer(0, item.m.vbo.slice(..));
                                pass.set_index_buffer(item.m.ebo.slice(..), wgpu::IndexFormat::Uint32);
                                if cur_inst_kind != kind_id {
                                    let inst_buf = match item.kind {
                                        InstKind::Main => view_gpu.mesh_instances.as_ref().unwrap(),
                                        InstKind::Preview => view_gpu.preview_instances.as_ref().unwrap(),
                                    };
                                    pass.set_vertex_buffer(1, inst_buf.slice(..));
                                    cur_inst_kind = kind_id;
                                }
                                model_bound = true;
                            }
                            let mat_bg = if layer_pass == PASS_WATER {
                                def_bg
                            } else {
                                mat.as_ref().map_or(def_bg, |mt| &mt.bind_group)
                            };
                            pass.set_bind_group(3, mat_bg, &[]);
                            pass.draw_indexed(*start..(*start + *n), 0, item.first..(item.first + item.count));
                            stats.draw_calls += 1;
                        }
                    }
                }
            }

            // Unit boxes (placeholders & selection boxes).
            if total_boxes > 0 {
                if let Some(box_buf) = &view_gpu.box_instances {
                    let pipe = if v.ortho {
                        &gpu.pipelines.mesh_box_alpha
                    } else {
                        &gpu.pipelines.mesh_opaque
                    };
                    let u_offset = if v.ortho { 256u32 } else { 0u32 };
                    pass.set_pipeline(pipe);
                    pass.set_bind_group(0, view_gpu.mesh_frame_bg.as_ref().unwrap(), &[]);
                    pass.set_bind_group(1, gpu.mesh_tex_bg.as_ref().unwrap(), &[]);
                    pass.set_bind_group(2, view_gpu.draw_u_bg.as_ref().unwrap(), &[u_offset]);
                    pass.set_bind_group(3, &gpu.default_mat_bg, &[]);
                    pass.set_vertex_buffer(0, gpu.box_vbo.slice(..));
                    pass.set_vertex_buffer(1, box_buf.slice(..));
                    pass.set_index_buffer(gpu.box_ebo.slice(..), wgpu::IndexFormat::Uint32);
                    if box_count > 0 {
                        pass.draw_indexed(0..36, 0, 0..box_count);
                        stats.draw_calls += 1;
                    }
                    if preview_box_count > 0 {
                        pass.draw_indexed(0..36, 0, box_count..total_boxes);
                        stats.draw_calls += 1;
                    }
                }
            }

            // Impostors.
            if !f.objects.impostors.is_empty() {
                if let Some(imp_buf) = &view_gpu.impostor_instances {
                    let count = (f.objects.impostors.len() / 8) as u32;
                    pass.set_pipeline(&gpu.pipelines.impostor);
                    pass.set_bind_group(0, view_gpu.impostor_bg.as_ref().unwrap(), &[]);
                    pass.set_vertex_buffer(0, gpu.quad_vbo.slice(..));
                    pass.set_vertex_buffer(1, imp_buf.slice(..));
                    pass.draw(0..4, 0..count);
                    stats.triangles += count as u64 * 2;
                    stats.impostors = count;
                    stats.draw_calls += 1;
                }
            }

            // Ocean surface.
            if draw_sea {
                pass.set_pipeline(&gpu.pipelines.water);
                pass.set_bind_group(0, view_gpu.water_frame_bg.as_ref().unwrap(), &[]);
                pass.set_bind_group(1, gpu.water_tex_bg.as_ref().unwrap(), &[]);
                pass.set_vertex_buffer(0, gpu.sea_vbo.slice(..));
                pass.set_index_buffer(gpu.sea_ebo.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..gpu.sea_index_count, 0, 0..1);
            }
        }

        let t_size = view_gpu.target.as_ref().unwrap().size;

        // 4. Optional half-res HBAO+ pass (ambient-only modulation in POST_WGSL).
        let ao_mats = eye_mats.filter(|_| !v.ortho && f.ao > 0 && is_lit);
        let mut occ_size: Option<[u32; 2]> = None;
        if let Some((proj, inv)) = ao_mats {
            let ow = (vp_size[0] / 2).max(1);
            let oh = (vp_size[1] / 2).max(1);
            ensure_occlusion_target(device, &mut view_gpu.occlusion, [ow, oh]);
            let ao_u = AoUniforms {
                inv,
                proj,
                texel_ao: [1.0 / t_size[0] as f32, 1.0 / t_size[1] as f32, f.ao.min(32) as f32, 0.0],
                look: ao_look(f.ao),
            };
            queue.write_buffer(&view_gpu.ao_u, 0, bytemuck::bytes_of(&ao_u));
            if view_gpu.ao_bg.is_none() || view_gpu.ao_bg_depth_size != t_size {
                view_gpu.ao_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ao_bg"),
                    layout: &gpu.layouts.ao,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: view_gpu.ao_u.as_entire_binding() },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view_gpu.target.as_ref().unwrap().depth_view),
                        },
                    ],
                }));
                view_gpu.ao_bg_depth_size = t_size;
            }
            let occ = view_gpu.occlusion.as_ref().unwrap();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ao_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &occ.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&gpu.pipelines.ao);
            pass.set_bind_group(0, view_gpu.ao_bg.as_ref().unwrap(), &[]);
            pass.draw(0..3, 0..1);
            occ_size = Some(occ.size);
        }

        // 5. Optional half-res Screen-Space GodRays pass (`godrayssun.emat`).
        let mut godrays_on = false;
        if !v.ortho && f.godrays && is_lit && l.sun[1] > -0.04 {
            let s = [l.sun[0] * 1000.0, l.sun[1] * 1000.0, l.sun[2] * 1000.0];
            let cx = vp[0] * s[0] + vp[4] * s[1] + vp[8] * s[2] + vp[12];
            let cy = vp[1] * s[0] + vp[5] * s[1] + vp[9] * s[2] + vp[13];
            let cw = vp[3] * s[0] + vp[7] * s[1] + vp[11] * s[2] + vp[15];
            let facing = ((v.forward[0] * l.sun[0] + v.forward[1] * l.sun[1] + v.forward[2] * l.sun[2]) + 0.12).clamp(0.0, 1.0);
            if cw > 0.001 && facing > 0.01 {
                let sun_uv_x = (cx / cw) * 0.5 + 0.5;
                let sun_uv_y = 0.5 - (cy / cw) * 0.5;
                if (-0.6..=1.6).contains(&sun_uv_x) && (-0.6..=1.6).contains(&sun_uv_y) {
                    // Size soft GodRays from native viewport resolution (not 2x supersampled target).
                    let gw = (vp_size[0] / 2).max(1);
                    let gh = (vp_size[1] / 2).max(1);
                    ensure_godrays_target(
                        device,
                        &mut view_gpu.godrays,
                        [gw, gh],
                        t_size,
                        &gpu.layouts.godrays,
                        &view_gpu.godrays_u,
                        &view_gpu.target.as_ref().unwrap().depth_view,
                    );
                    let sun_elev = ((l.sun[1] + 0.03) / 0.10).clamp(0.0, 1.0);
                    let gr_str = mc.sky.as_ref().map_or(0.06, |sk| sk.godray_strength);
                    let cloud_atten = (1.0 - mc.overcast * 0.72).max(0.05);
                    let intensity = (0.28 + 2.8 * gr_str).clamp(0.12, 0.80) * facing * sun_elev * cloud_atten;
                    let overburn = 0.25 * facing * sun_elev * cloud_atten;
                    let gr_u = GodRaysUniforms {
                        sun_screen: [sun_uv_x, sun_uv_y, intensity, overburn],
                        sun_color_aspect: [
                            l.sky_around_sun[0].max(l.sun_color[0] * 0.35) * 0.55,
                            l.sky_around_sun[1].max(l.sun_color[1] * 0.35) * 0.55,
                            l.sky_around_sun[2].max(l.sun_color[2] * 0.35) * 0.55,
                            v.aspect,
                        ],
                        overburn: [0.025, 0.175, 1.0, 0.0],
                    };
                    queue.write_buffer(&view_gpu.godrays_u, 0, bytemuck::bytes_of(&gr_u));
                    let gr = view_gpu.godrays.as_ref().unwrap();
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("godrays_pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &gr.tex.view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(&gpu.pipelines.godrays);
                    pass.set_bind_group(0, &gr.bg, &[]);
                    pass.draw(0..3, 0..1);
                    godrays_on = true;
                }
            }
        }

        // 6. Optional 5-level HDR Bloom pyramid (`glow.emat`).
        let filmic = dz_core::sky::FilmicParams::default();
        let bloom_on = !v.ortho && f.bloom && is_lit;
        if bloom_on {
            ensure_bloom_chain(
                device,
                queue,
                &mut view_gpu.bloom,
                t_size,
                vp_size,
                &gpu.layouts.bloom,
                &gpu.samplers.linear_clamp,
                &view_gpu.target.as_ref().unwrap().color_view,
                &filmic,
            );
            let bloom = view_gpu.bloom.as_ref().unwrap();
            // Prefilter full HDR color -> mip 0 (half-res).
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bloom_pre"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &bloom.mips[0].view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&gpu.pipelines.bloom_pre);
                pass.set_bind_group(0, &bloom.pre_bg, &[]);
                pass.draw(0..3, 0..1);
            }
            // Downsample mip i -> mip i+1 (13-tap).
            for i in 0..4 {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bloom_down"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &bloom.mips[i + 1].view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&gpu.pipelines.bloom_down);
                pass.set_bind_group(0, &bloom.down_bgs[i], &[]);
                pass.draw(0..3, 0..1);
            }
            // Additive tent upsample mip i+1 -> mip i.
            for i in (0..4).rev() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bloom_up"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &bloom.mips[i].view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&gpu.pipelines.bloom_up);
                pass.set_bind_group(0, &bloom.up_bgs[i], &[]);
                pass.draw(0..3, 0..1);
            }
        }

        // 7. Optional GPU 1×1 Auto-Exposure (`glow.emat`: TargetBrightness 0.25, Speed 6).
        let auto_exp_on = !v.ortho && f.auto_exposure && l.filmic && is_lit;
        if auto_exp_on {
            if view_gpu.lum_bg.is_none() || view_gpu.lum_bg_size != t_size {
                view_gpu.lum_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("lum_bg"),
                    layout: &gpu.layouts.lum_down,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&gpu.samplers.linear_clamp) },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view_gpu.target.as_ref().unwrap().color_view),
                        },
                    ],
                }));
                view_gpu.lum_bg_size = t_size;
            }
            // Pass A: 16×16 log-luminance reduction.
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("lum_down"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view_gpu.lum16.view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&gpu.pipelines.lum_down);
                pass.set_bind_group(0, view_gpu.lum_bg.as_ref().unwrap(), &[]);
                pass.draw(0..3, 0..1);
            }
            // Pass B: 1×1 smooth temporal adaptation.
            let next_flip = 1 - view_gpu.exp_flip;
            let exp_u = ExposureUniforms {
                params: [l.desired_luminance, l.ev_min, l.ev_max, f.dt],
                params2: [1.0, 6.0, 6.0, (!view_gpu.exp_inited) as i32 as f32],
            };
            queue.write_buffer(&view_gpu.exposure_u, 0, bytemuck::bytes_of(&exp_u));
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("exposure_adapt"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view_gpu.exp_ping[next_flip].view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&gpu.pipelines.exposure_adapt);
                pass.set_bind_group(0, &view_gpu.adapt_bgs[next_flip], &[]);
                pass.draw(0..3, 0..1);
            }
            view_gpu.exp_flip = next_flip;
            view_gpu.exp_inited = true;
        } else {
            view_gpu.exp_inited = false;
        }

        // 8. Prepare PostUniforms and Post BindGroup for `paint()` on the egui pass.
        // Scale 5-level additive pyramid to match DayZ `BloomIntensity = 0.75`.
        let bloom_strength = if bloom_on { filmic.bloom_intensity * 0.14 } else { 0.0 };
        let post_u = PostUniforms {
            texels: [
                1.0 / t_size[0] as f32,
                1.0 / t_size[1] as f32,
                occ_size.map_or(1.0, |o| 1.0 / o[0] as f32),
                occ_size.map_or(1.0, |o| 1.0 / o[1] as f32),
            ],
            params: [
                occ_size.is_some() as i32 as f32,
                (f.smoothing > 0) as i32 as f32,
                bloom_strength,
                godrays_on as i32 as f32,
            ],
            tone_params: [
                l.exposure,
                l.filmic as i32 as f32,
                auto_exp_on as i32 as f32,
                is_lit as i32 as f32,
            ],
            filmic_abcd: [filmic.shoulder, filmic.linear_strength, filmic.linear_angle, filmic.toe_strength],
            filmic_efbw: [filmic.toe_num, filmic.toe_den, filmic.exposure_bias, filmic.white_point],
        };
        queue.write_buffer(&view_gpu.post_u, 0, bytemuck::bytes_of(&post_u));

        let occ_view = if occ_size.is_some() {
            &view_gpu.occlusion.as_ref().unwrap().view
        } else {
            &gpu.fallback_clear.view
        };
        let bloom_view = if bloom_on {
            &view_gpu.bloom.as_ref().unwrap().mips[0].view
        } else {
            &gpu.fallback_clear.view
        };
        let gr_view = if godrays_on {
            &view_gpu.godrays.as_ref().unwrap().tex.view
        } else {
            &gpu.fallback_clear.view
        };
        let key = (t_size, occ_size, bloom_on, godrays_on);
        if view_gpu.post_bg_key != key {
            view_gpu.post_bgs = [None, None];
            view_gpu.post_bg_key = key;
        }
        let exp_idx = view_gpu.exp_flip;
        if view_gpu.post_bgs[exp_idx].is_none() {
            view_gpu.post_bgs[exp_idx] = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post_bg"),
                layout: &gpu.layouts.post,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: view_gpu.post_u.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gpu.samplers.linear_clamp) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gpu.samplers.nearest_clamp) },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&view_gpu.target.as_ref().unwrap().color_view),
                    },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(occ_view) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(bloom_view) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(gr_view) },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(&view_gpu.exp_ping[exp_idx].view),
                    },
                ],
            }));
        }

        let post_bg = view_gpu.post_bgs[exp_idx].clone()?;
        let post_pipe = gpu.pipelines.post.clone();

        // The finished view once more, small, without anything the editor draws over it.
        if let Some(to) = &f.picture {
            let small = (PICTURE_WIDTH as f32 / vp_size[0].max(1) as f32).min(1.0);
            let size = vp_size.map(|v| ((v as f32 * small) as u32).max(1));
            let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("view_picture"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            {
                let view = tex.create_view(&Default::default());
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("view_picture_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&post_pipe);
                pass.set_bind_group(0, &post_bg, &[]);
                pass.draw(0..3, 0..1);
            }
            let stride = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("view_picture"),
                size: stride as u64 * size[1] as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(size[1]) };
            encoder.copy_texture_to_buffer(tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, extent);
            let bgra = matches!(target_format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
            self.picture = Some(ViewPicture { buffer, size, stride, bgra, to: to.clone() });
        }

        stats.gpu_submit_ms = view_started.elapsed().as_secs_f32() * 1000.0;
        self.stats = stats;
        if let Some(slot) = self.view_stats.get_mut(f.viewport_key as usize) {
            *slot = stats;
        }
        Some((post_pipe, post_bg))
    }

    fn prepare_model_preview(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_format: wgpu::TextureFormat,
        f: &ModelPreviewFrame,
        vp_size: [u32; 2],
    ) -> Option<(Arc<wgpu::RenderPipeline>, wgpu::BindGroup)> {
        self.process_uploads(device, queue, encoder, target_format);
        let now = self.now();
        let gpu = self.gpu.as_mut()?;
        for (key, _) in &f.instances {
            if let Some(m) = gpu.models.get_mut(key) {
                m.used = now;
            }
        }
        gpu.ensure_scene_bind_groups(device);

        const PREVIEW_SLOT: u8 = 254;
        let view_gpu = gpu.views.entry(PREVIEW_SLOT).or_insert_with(|| {
            ViewGpu::new(device, queue, &gpu.layouts, &gpu.samplers)
        });
        let tw = vp_size[0].clamp(1, gpu.max_tex.max(1));
        let th = vp_size[1].clamp(1, gpu.max_tex.max(1));
        ensure_target(device, &mut view_gpu.target, [tw, th]);

        let sun = crate::camera::norm([0.35, 0.88, -0.32]);
        let sun_col = [0.85f32, 0.82, 0.76];
        let amb = [0.32f32, 0.35, 0.42];
        let gnd = [0.10f32, 0.11, 0.10];
        let exposure = 1.0f32;
        let vp_wgpu = gl_to_wgpu_z(f.view.vp);

        let sky_u = SkyUniforms {
            f_exp: [f.view.forward[0], f.view.forward[1], f.view.forward[2], exposure],
            r_time: [f.view.right[0], f.view.right[1], f.view.right[2], 0.0],
            u_stars: [f.view.up[0], f.view.up[1], f.view.up[2], 0.0],
            sun_overcast: [sun[0], sun[1], sun[2], 0.15],
            t_flags: [f.view.tan_half_fov * f.view.aspect, f.view.tan_half_fov, 0.0, 0.0],
            ..SkyUniforms::of(None, &gpu.sky_pictures, 0.0)
        };
        queue.write_buffer(&view_gpu.sky_u, 0, bytemuck::bytes_of(&sky_u));

        let mesh_frame_u = MeshFrameUniforms {
            vp: vp_wgpu,
            inv_vp: [
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ],
            lights: [vp_wgpu; 3],
            csm_splits: [0.0; 4],
            csm_biases: [0.0; 4],
            cam_cell: [0.0, 0.0, 0.0, gpu.cell.max(1.0)],
            eye_exp: [f.view.eye[0], f.view.eye[1], f.view.eye[2], exposure],
            sun_fog: [sun[0], sun[1], sun[2], 0.0],
            sun_col_haze: [sun_col[0], sun_col[1], sun_col[2], 0.0],
            amb_haze: [amb[0], amb[1], amb[2], 1.0],
            gnd_vw: [gnd[0], gnd[1], gnd[2], tw as f32],
            bidirect_vh: [0.05, 0.05, 0.05, th as f32],
            water_deep_fog: [0.47, 0.53, 0.59, 0.0],
            foam_col_fog: [0.2667, 0.2667, 0.251, 0.0],
            size_time_bias: [gpu.size[0], gpu.size[1], 0.0, 0.0],
            wave0: [0.081, 9.0, 0.745, 256.0],
            wave1: [4.0, 1.0, 0.0, 0.0],
            flags: [0, 0, 0, 6],
            fog_color: PLAIN_FOG,
            fog_sun_color: PLAIN_FOG,
        };
        queue.write_buffer(&view_gpu.mesh_frame_u, 0, bytemuck::bytes_of(&mesh_frame_u));

        // Pack ground slab at instance 0, building instances at 1..=len, then preview cylinders.
        let [fx, fy, fz, half] = f.floor;
        let sx = (half * 2.5).max(8.0);
        let cyl_base = 1 + f.instances.len();
        let mut flat: Vec<f32> = Vec::with_capacity((cyl_base + f.cylinders.len()) * 16);
        flat.extend_from_slice(&[
            sx, 0.0, 0.0, fx,
            0.0, 0.04, 0.0, fy - 0.025,
            0.0, 0.0, sx, fz,
            0.28, 0.30, 0.33, 0.95,
        ]);
        for (_, mat) in &f.instances {
            flat.extend_from_slice(mat);
        }
        for cyl in &f.cylinders {
            flat.extend_from_slice(&[
                cyl.radius, 0.0, 0.0, cyl.pos[0],
                0.0, cyl.height, 0.0, cyl.pos[1],
                0.0, 0.0, cyl.radius, cyl.pos[2],
                cyl.color[0], cyl.color[1], cyl.color[2], 0.95,
            ]);
        }
        grow_buffer(
            device,
            queue,
            &mut view_gpu.preview_instances,
            "preview_model_instances",
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&flat),
            64,
        );

        // Slot 0 = ground slab, Slot 1 = building meshes, Slot 2+ = decal/pond overrides.
        let clip_y = f.clip_y.unwrap_or(1e9);
        let mut draw_uniforms = vec![
            MeshDrawUniforms {
                pond_body: [0.0; 4],
                pond_fx_alpha_clip: [0.0, 0.0, 1.0, 1e9],
                flags: [0.0, 0.0, 0.0, 0.0],
                _pad: [0.0; 52],
            },
            MeshDrawUniforms {
                pond_body: [0.0; 4],
                pond_fx_alpha_clip: [0.0, 0.0, 1.0, clip_y],
                flags: [0.0, 0.0, 0.0, 0.0],
                _pad: [0.0; 52],
            },
            MeshDrawUniforms {
                pond_body: [0.0; 4],
                pond_fx_alpha_clip: [0.0, 0.0, 1.0, clip_y],
                flags: [0.0, 0.0, 1.0, 0.0],
                _pad: [0.0; 52],
            },
        ];
        let mut water_slot: Vec<(usize, u32)> = Vec::new();
        for (idx, (key, _)) in f.instances.iter().enumerate() {
            if let Some(m) = gpu.models.get(key) {
                if m.passes & PASS_WATER != 0 {
                    let lk = m.water_look;
                    let slot = draw_uniforms.len() as u32;
                    draw_uniforms.push(MeshDrawUniforms {
                        pond_body: [lk.body[0], lk.body[1], lk.body[2], lk.clear],
                        pond_fx_alpha_clip: [lk.wave, lk.tex_blend, 1.0, clip_y],
                        flags: [0.0, 0.0, 0.0, 0.0],
                        _pad: [0.0; 52],
                    });
                    water_slot.push((idx, slot));
                }
            }
        }
        // Uniform slots for preview cylinders grouped by quantized alpha so consecutive batches draw instanced.
        let mut cyl_alpha_slots: Vec<(u8, u32)> = Vec::new();
        let mut cyl_batches: Vec<(u32, u32, bool, u32)> = Vec::new(); // (start_inst, end_inst, hollow, u_slot)
        for (idx, cyl) in f.cylinders.iter().enumerate() {
            let a_u8 = (cyl.color[3].clamp(0.0, 1.0) * 255.0).round() as u8;
            let u_slot = if let Some(&(_, slot)) = cyl_alpha_slots.iter().find(|&&(k, _)| k == a_u8) {
                slot
            } else {
                let slot = draw_uniforms.len() as u32;
                draw_uniforms.push(MeshDrawUniforms {
                    pond_body: [0.0; 4],
                    pond_fx_alpha_clip: [0.0, 0.0, a_u8 as f32 / 255.0, clip_y],
                    flags: [0.0, 0.0, 0.0, 0.0],
                    _pad: [0.0; 52],
                });
                cyl_alpha_slots.push((a_u8, slot));
                slot
            };
            let inst_i = (cyl_base + idx) as u32;
            if let Some(last) = cyl_batches.last_mut() {
                if last.1 == inst_i && last.2 == cyl.hollow && last.3 == u_slot {
                    last.1 = inst_i + 1;
                    continue;
                }
            }
            cyl_batches.push((inst_i, inst_i + 1, cyl.hollow, u_slot));
        }

        if grow_buffer(
            device,
            queue,
            &mut view_gpu.draw_u_buf,
            "preview_draw_uniforms",
            wgpu::BufferUsages::UNIFORM,
            bytemuck::cast_slice(&draw_uniforms),
            256 * 3,
        ) || view_gpu.draw_u_bg.is_none()
        {
            view_gpu.draw_u_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("preview_draw_bg"),
                layout: &gpu.layouts.mesh_draw,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_gpu.draw_u_buf.as_ref().unwrap(),
                        offset: 0,
                        size: NonZeroU64::new(std::mem::size_of::<MeshDrawUniforms>() as u64),
                    }),
                }],
            }));
        }

        ensure_view_frame_bgs(
            device,
            view_gpu,
            &gpu.layouts,
            &gpu.samplers,
            &gpu.impostors,
            gpu.atmosphere_tex.as_ref().unwrap_or(&gpu.fallback_gray),
            gpu.env_tex.as_ref().unwrap_or(&gpu.fallback_gray),
            &gpu.sky_pictures,
            None,
        );

        let target = view_gpu.target.as_ref().unwrap();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("model_preview_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.55, g: 0.66, b: 0.78, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // Sky.
            pass.set_pipeline(&gpu.pipelines.sky);
            pass.set_bind_group(0, view_gpu.sky_bg.as_ref().unwrap(), &[]);
            pass.draw(0..3, 0..1);

            let mesh_frame_bg = view_gpu.mesh_frame_bg.as_ref().unwrap();
            let mesh_tex_bg = gpu.mesh_tex_bg.as_ref().unwrap();
            let draw_u_bg = view_gpu.draw_u_bg.as_ref().unwrap();
            let inst_buf = view_gpu.preview_instances.as_ref().unwrap();

            // Ground slab (instance 0).
            pass.set_pipeline(&gpu.pipelines.mesh_opaque);
            pass.set_bind_group(0, mesh_frame_bg, &[]);
            pass.set_bind_group(1, mesh_tex_bg, &[]);
            pass.set_bind_group(2, draw_u_bg, &[0]);
            pass.set_bind_group(3, &gpu.default_mat_bg, &[]);
            pass.set_vertex_buffer(0, gpu.box_vbo.slice(..));
            pass.set_vertex_buffer(1, inst_buf.slice(..));
            pass.set_index_buffer(gpu.box_ebo.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..36, 0, 0..1);

            // Preview instances (1..=len).
            if !f.instances.is_empty() {
                for bpass in [PASS_OPAQUE, PASS_DECAL, PASS_BLEND, PASS_WATER] {
                    for (idx, (key, _)) in f.instances.iter().enumerate() {
                        let Some(m) = gpu.models.get(key) else { continue };
                        if m.passes & bpass == 0 {
                            continue;
                        }
                        let u_idx = match bpass {
                            PASS_OPAQUE => 1u32,
                            PASS_DECAL | PASS_BLEND => 2u32,
                            _ => water_slot.iter().find(|x| x.0 == idx).map_or(1, |x| x.1),
                        };
                        for ((start, n, _has_tex, def_bg, _def_sh_bg, mat), mp) in
                            m.batches.iter().zip(&m.batch_pass)
                        {
                            if *mp != bpass || *n == 0 {
                                continue;
                            }
                            let pipe = match bpass {
                                PASS_OPAQUE => &gpu.pipelines.mesh_opaque,
                                PASS_DECAL => &gpu.pipelines.mesh_decal,
                                PASS_BLEND => {
                                    if mat.as_ref().is_some_and(|mt| mt.blend == forest_core::model3d::Blend::Add) {
                                        &gpu.pipelines.mesh_blend_add
                                    } else {
                                        &gpu.pipelines.mesh_blend_alpha
                                    }
                                }
                                _ => &gpu.pipelines.mesh_water,
                            };
                            let mat_bg = if bpass == PASS_WATER {
                                def_bg
                            } else {
                                mat.as_ref().map_or(def_bg, |mt| &mt.bind_group)
                            };
                            pass.set_pipeline(pipe);
                            pass.set_bind_group(0, mesh_frame_bg, &[]);
                            pass.set_bind_group(1, mesh_tex_bg, &[]);
                            pass.set_bind_group(2, draw_u_bg, &[u_idx * 256]);
                            pass.set_bind_group(3, mat_bg, &[]);
                            pass.set_vertex_buffer(0, m.vbo.slice(..));
                            pass.set_vertex_buffer(1, inst_buf.slice(..));
                            pass.set_index_buffer(m.ebo.slice(..), wgpu::IndexFormat::Uint32);
                            let inst_i = (idx + 1) as u32;
                            pass.draw_indexed(*start..(*start + *n), 0, inst_i..(inst_i + 1));
                        }
                    }
                }
            }

            // Depth-tested translucent cylinders / range rings drawn over the building depth buffer.
            if !cyl_batches.is_empty() {
                pass.set_pipeline(&gpu.pipelines.mesh_blend_alpha);
                pass.set_bind_group(0, mesh_frame_bg, &[]);
                pass.set_bind_group(1, mesh_tex_bg, &[]);
                pass.set_bind_group(3, &gpu.default_mat_bg, &[]);
                pass.set_vertex_buffer(0, gpu.cyl_vbo.slice(..));
                pass.set_vertex_buffer(1, inst_buf.slice(..));
                pass.set_index_buffer(gpu.cyl_ebo.slice(..), wgpu::IndexFormat::Uint32);
                for (start_inst, end_inst, hollow, u_slot) in cyl_batches {
                    pass.set_bind_group(2, draw_u_bg, &[u_slot * 256]);
                    let idx_end = if hollow { gpu.cyl_side_index_count } else { gpu.cyl_index_count };
                    pass.draw_indexed(0..idx_end, 0, start_inst..end_inst);
                }
            }
        }

        let t_size = view_gpu.target.as_ref().unwrap().size;
        let filmic = dz_core::sky::FilmicParams::default();
        let post_u = PostUniforms {
            texels: [1.0 / t_size[0] as f32, 1.0 / t_size[1] as f32, 1.0, 1.0],
            params: [0.0, 0.0, 0.0, 0.0],
            tone_params: [exposure, 1.0, 0.0, 1.0],
            filmic_abcd: [filmic.shoulder, filmic.linear_strength, filmic.linear_angle, filmic.toe_strength],
            filmic_efbw: [filmic.toe_num, filmic.toe_den, filmic.exposure_bias, filmic.white_point],
        };
        queue.write_buffer(&view_gpu.post_u, 0, bytemuck::bytes_of(&post_u));
        let key = (t_size, None, false, false);
        if view_gpu.post_bgs[0].is_none() || view_gpu.post_bg_key != key {
            view_gpu.post_bgs[0] = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("preview_post_bg"),
                layout: &gpu.layouts.post,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: view_gpu.post_u.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gpu.samplers.linear_clamp) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gpu.samplers.nearest_clamp) },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&view_gpu.target.as_ref().unwrap().color_view),
                    },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&gpu.fallback_clear.view) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&gpu.fallback_clear.view) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&gpu.fallback_clear.view) },
                    wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&gpu.fallback_exp.view) },
                ],
            }));
            view_gpu.post_bg_key = key;
        }

        Some((gpu.pipelines.post.clone(), view_gpu.post_bgs[0].clone()?))
    }
}

/// The card's own memory, in bytes; 0 when it cannot be told, or when the card has none and takes
/// that of the computer.
pub fn card_memory(adapter: &wgpu::Adapter) -> u64 {
    if adapter.get_info().device_type != wgpu::DeviceType::DiscreteGpu {
        return 0;
    }
    // SAFETY: only reads what the driver says of the card, through handles the adapter keeps alive.
    unsafe {
        adapter.as_hal::<wgpu::hal::api::Vulkan, _, _>(|a| {
            a.map_or(0, |a| {
                let m = a.shared_instance().raw_instance().get_physical_device_memory_properties(a.raw_physical_device());
                // The lowest flag marks memory of the card itself (DEVICE_LOCAL).
                m.memory_heaps[..m.memory_heap_count as usize].iter().filter(|h| h.flags.as_raw() & 1 != 0).map(|h| h.size).max().unwrap_or(0)
            })
        })
    }
}

/// Bytes of models and textures kept on the card by default: reserves 18% of VRAM (clamped
/// to 1.5–2.5 GB) for render targets, CSM, terrain and other programs, up to 24 GB for models.
/// On a 12 GB card this yields ~9.8 GB instead of 8 GB.
fn model_budget(card_memory: u64) -> usize {
    const GB: u64 = 1 << 30;
    if card_memory == 0 {
        return (GB * 3 / 2) as usize;
    }
    let reserve = (card_memory * 18 / 100).clamp(GB * 3 / 2, GB * 5 / 2);
    card_memory.saturating_sub(reserve).clamp(GB * 3 / 2, GB * 24) as usize
}

/// Aligns tracked GPU resource sizes to 64 KiB instead of rounding up to a power of two,
/// matching sub-allocated block allocators used by wgpu on Vulkan.
fn bytes_taken(bytes: usize) -> usize {
    (bytes + 65_535) & !65_535
}

fn upload_r8_linear(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<Tex2d>,
    label: &str,
    width: i32,
    height: i32,
    data: &[u8],
) {
    upload_flat(device, queue, slot, label, width, height, data, wgpu::TextureFormat::R8Unorm, 1);
}

/// A texture without mipmaps, of `bytes` bytes a pixel; nothing to upload empties the slot.
#[allow(clippy::too_many_arguments)]
fn upload_flat(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<Tex2d>,
    label: &str,
    width: i32,
    height: i32,
    data: &[u8],
    format: wgpu::TextureFormat,
    bytes: u32,
) {
    if data.is_empty() || width <= 0 || height <= 0 {
        *slot = None;
        return;
    }
    let (w, h) = (width as u32, height as u32);
    let tex = Tex2d::empty(
        device,
        label,
        w,
        h,
        format,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        1,
        1,
    );
    let size = (w * h * bytes) as usize;
    if data.len() >= size {
        queue.write_texture(
            tex.tex.as_image_copy(),
            &data[..size],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * bytes),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }
    *slot = Some(tex);
}

impl SkyUniforms {
    /// The part that draws the game's sky, off without one. A missing picture is see-through.
    fn of(sky: Option<&SkyFrame>, pictures: &HashMap<String, (Tex2d, [f32; 4], [u32; 4])>, time: f32) -> Self {
        let mut u = <Self as bytemuck::Zeroable>::zeroed();
        let Some(s) = sky.filter(|s| pictures.contains_key(&s.pictures[0])) else { return u };
        let turn = |speed: f32| (time * speed / 360.0).fract();
        u.game = [1.0, s.mix, turn(s.far_cloud_turn), turn(s.cloud_turn)];
        let l = &s.light;
        u.light_sky = [l.sky[0], l.sky[1], l.sky[2], s.through];
        u.light_sun = [l.around_sun[0], l.around_sun[1], l.around_sun[2], 0.0];
        u.light_haze = [l.sky[0] * s.haze[0], l.sky[1] * s.haze[1], l.sky[2] * s.haze[2], 0.0];
        for (i, name) in s.pictures.iter().enumerate() {
            match pictures.get(name) {
                Some((_, inv, order)) => (u.inverted[i], u.order[i]) = (*inv, *order),
                // Channel 4 is one, so inverted it is nothing at all.
                None => (u.inverted[i], u.order[i]) = ([1.0; 4], [4; 4]),
            }
        }
        u
    }
}

/// Gives the card a texture as its file keeps it. Also where its colours are: which are stored
/// inverted, and the stored channel of R, G, B and A (4 is one); and its size in bytes.
fn upload_blocks(device: &wgpu::Device, queue: &wgpu::Queue, name: &str, raw: &forest_core::paa::Raw) -> Option<(Tex2d, [f32; 4], [u32; 4], usize)> {
    if raw.mips.is_empty() {
        return None;
    }
    let (bw, bh, _) = raw.mips[0];
    let block_bytes: u32 = if raw.dxt5 { 16 } else { 8 };
    let fmt = if raw.dxt5 {
        wgpu::TextureFormat::Bc3RgbaUnorm
    } else {
        wgpu::TextureFormat::Bc1RgbaUnorm
    };
    let valid_mips = bw >= 4
        && bh >= 4
        && bw % 4 == 0
        && bh % 4 == 0
        && raw.mips.iter().enumerate().all(|(lvl, (mw, mh, data))| {
            let ew = (bw >> lvl).max(1);
            let eh = (bh >> lvl).max(1);
            let expected = (ew.div_ceil(4) * eh.div_ceil(4) * block_bytes) as usize;
            *mw == ew && *mh == eh && data.len() == expected
        });
    if !valid_mips {
        return None;
    }
    let mips = raw.mips.len() as u32;
    let tex = Tex2d::empty(
        device,
        name,
        bw,
        bh,
        fmt,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        mips,
        1,
    );
    let mut total_bytes = 0usize;
    for (lvl, (mw, mh, data)) in raw.mips.iter().enumerate() {
        let pw = mw.div_ceil(4) * 4;
        let ph = mh.div_ceil(4) * 4;
        let bpr = mw.div_ceil(4) * block_bytes;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex.tex,
                mip_level: lvl as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bpr),
                rows_per_image: Some(mh.div_ceil(4)),
            },
            wgpu::Extent3d { width: pw, height: ph, depth_or_array_layers: 1 },
        );
        total_bytes += data.len();
    }
    let mut inv = [0.0f32; 4];
    let mut swz = [0u32, 1, 2, 3];
    for (target, channel) in [(1, 0), (2, 1), (3, 2), (0, 3)] {
        let source = raw.swizzle[target];
        swz[channel] = match source {
            0 | 4 => 3, // A
            1 | 5 => 0, // R
            2 | 6 => 1, // G
            3 | 7 => 2, // B
            _ => 4,     // 1.0
        };
        if (4..8).contains(&source) {
            inv[channel] = 1.0;
        }
    }
    Some((tex, inv, swz, total_bytes))
}

fn ensure_target(device: &wgpu::Device, slot: &mut Option<Target>, size: [u32; 2]) {
    if slot.as_ref().is_some_and(|t| t.size == size) {
        return;
    }
    let color = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("view_color_hdr"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("view_depth"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    let terrain_depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("view_terrain_depth"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let terrain_depth_view = terrain_depth.create_view(&wgpu::TextureViewDescriptor::default());
    *slot = Some(Target {
        _color: color,
        color_view,
        depth,
        depth_view,
        terrain_depth,
        terrain_depth_view,
        size,
    });
}

#[allow(clippy::too_many_arguments)]
fn ensure_bloom_chain(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<BloomChain>,
    src_size: [u32; 2],
    vp_size: [u32; 2],
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    src_view: &wgpu::TextureView,
    filmic: &dz_core::sky::FilmicParams,
) {
    if slot.as_ref().is_some_and(|b| b.src_size == src_size && b.vp_size == vp_size) {
        return;
    }
    // Size the 5-level bloom pyramid from native `vp_size` so FXAA+1.5x / FXAA+2x don't
    // pay 4x fillrate for a soft low-frequency blur.
    let mut sizes = [[1u32; 2]; 5];
    let (mut w, mut h) = ((vp_size[0] / 2).max(1), (vp_size[1] / 2).max(1));
    for sz in &mut sizes {
        *sz = [w, h];
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    let mips: [Tex2d; 5] = std::array::from_fn(|i| {
        Tex2d::empty(
            device,
            "bloom_mip",
            sizes[i][0],
            sizes[i][1],
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            1,
            1,
        )
    });
    let make_u = |data: &BloomUniforms| {
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bloom_u"),
            size: std::mem::size_of::<BloomUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buf, 0, bytemuck::bytes_of(data));
        buf
    };
    let make_bg = |buf: &wgpu::Buffer, view: &wgpu::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bloom_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(view) },
            ],
        })
    };
    // Prefilter threshold sits above mid-sky/terrain (~0.5) so sun disc, bright sky, and water glints bloom cleanly.
    let pre_u = make_u(&BloomUniforms {
        texel_thresh: [
            1.0 / src_size[0] as f32,
            1.0 / src_size[1] as f32,
            filmic.bloom_threshold.max(0.65),
            filmic.bloom_steepness,
        ],
        params: [1.0, 0.0, 0.0, 0.0],
    });
    let pre_bg = make_bg(&pre_u, src_view);
    let down_u: [wgpu::Buffer; 4] = std::array::from_fn(|i| {
        make_u(&BloomUniforms {
            texel_thresh: [1.0 / sizes[i][0] as f32, 1.0 / sizes[i][1] as f32, 0.0, 0.0],
            params: [1.0, 0.0, 0.0, 0.0],
        })
    });
    let down_bgs: [wgpu::BindGroup; 4] = std::array::from_fn(|i| make_bg(&down_u[i], &mips[i].view));
    let up_u: [wgpu::Buffer; 4] = std::array::from_fn(|i| {
        make_u(&BloomUniforms {
            texel_thresh: [1.0 / sizes[i + 1][0] as f32, 1.0 / sizes[i + 1][1] as f32, 0.0, 0.0],
            params: [1.15, 0.0, 0.0, 0.0],
        })
    });
    let up_bgs: [wgpu::BindGroup; 4] = std::array::from_fn(|i| make_bg(&up_u[i], &mips[i + 1].view));
    *slot = Some(BloomChain {
        mips,
        src_size,
        vp_size,
        _pre_u: pre_u,
        _down_u: down_u,
        _up_u: up_u,
        pre_bg,
        down_bgs,
        up_bgs,
    });
}

fn ensure_godrays_target(
    device: &wgpu::Device,
    slot: &mut Option<GodRaysTarget>,
    size: [u32; 2],
    depth_size: [u32; 2],
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    depth_view: &wgpu::TextureView,
) {
    if slot.as_ref().is_some_and(|g| g.size == size && g.depth_size == depth_size) {
        return;
    }
    let tex = Tex2d::empty(
        device,
        "godrays",
        size[0],
        size[1],
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        1,
        1,
    );
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("godrays_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth_view) },
        ],
    });
    *slot = Some(GodRaysTarget { tex, size, depth_size, bg });
}

/// Builds closed vertical triangular prisms for C1 terrain-depth projection.
///
/// Each source triangle `(v0, v1, v2)` produces 6 prism vertices (bottom `w = -1`, top `w = +1`)
/// and 8 outward-CCW triangles (24 indices) in left-handed world space (inward cross product),
/// so rendering with `CullMode::Front` draws the prism's back faces cleanly at any camera angle,
/// including when the camera is inside the prism volume.
fn build_prism_geometry(
    vertices: &[f32],
    indices: &[u32],
    batches: &[(u32, u32, bool, wgpu::BindGroup, wgpu::BindGroup, Option<MatGpu>)],
) -> (Vec<f32>, Vec<u32>, Vec<(u32, u32)>) {
    let total_tris = indices.len() / 3;
    let mut pv: Vec<f32> = Vec::with_capacity(total_tris * 6 * 24);
    let mut pi: Vec<u32> = Vec::with_capacity(total_tris * 24);
    let mut pb: Vec<(u32, u32)> = Vec::with_capacity(batches.len());
    let mut v_count = 0u32;

    for &(start, count, _, _, _, _) in batches {
        let p_start = pi.len() as u32;
        let end = (start + count) as usize;
        if end <= indices.len() {
            for tri in indices[start as usize..end].chunks_exact(3) {
                let (i0, i1, i2) = (tri[0] as usize * 10, tri[1] as usize * 10, tri[2] as usize * 10);
                if i0 + 10 > vertices.len() || i1 + 10 > vertices.len() || i2 + 10 > vertices.len() {
                    continue;
                }
                let (v0, v1, v2) = (&vertices[i0..i0 + 10], &vertices[i1..i1 + 10], &vertices[i2..i2 + 10]);
                let p0 = [v0[0], v0[2]];
                let mut p1 = [v1[0], v1[2]];
                let mut p2 = [v2[0], v2[2]];
                let uv0 = [v0[6], v0[7]];
                let mut uv1 = [v1[6], v1[7]];
                let mut uv2 = [v2[6], v2[7]];
                let uv2_0 = [v0[8], v0[9]];
                let mut uv2_1 = [v1[8], v1[9]];
                let mut uv2_2 = [v2[8], v2[9]];

                let area2 = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p1[1] - p0[1]) * (p2[0] - p0[0]);
                if area2.abs() < 1e-6 {
                    continue;
                }
                if area2 < 0.0 {
                    std::mem::swap(&mut p1, &mut p2);
                    std::mem::swap(&mut uv1, &mut uv2);
                    std::mem::swap(&mut uv2_1, &mut uv2_2);
                }
                let y_span = v0[1].max(v1[1]).max(v2[1]) - v0[1].min(v1[1]).min(v2[1]);
                let margin = (y_span + 8.0).max(8.0);

                let base = v_count;
                for &(w, p) in &[
                    (-1.0f32, p0), (-1.0, p1), (-1.0, p2),
                    ( 1.0f32, p0), ( 1.0, p1), ( 1.0, p2),
                ] {
                    pv.extend_from_slice(&[
                        p[0], 0.0, p[1], w,
                        p0[0], p0[1], p1[0], p1[1],
                        p2[0], p2[1], margin, 0.0,
                        uv0[0], uv0[1], uv1[0], uv1[1],
                        uv2[0], uv2[1], uv2_0[0], uv2_0[1],
                        uv2_1[0], uv2_1[1], uv2_2[0], uv2_2[1],
                    ]);
                }
                v_count += 6;
                let (b0, b1, b2) = (base, base + 1, base + 2);
                let (t0, t1, t2) = (base + 3, base + 4, base + 5);
                pi.extend_from_slice(&[
                    t0, t1, t2,
                    b0, b2, b1,
                    b0, b1, t1, b0, t1, t0,
                    b1, b2, t2, b1, t2, t1,
                    b2, b0, t0, b2, t0, t2,
                ]);
            }
        }
        pb.push((p_start, pi.len() as u32 - p_start));
    }
    (pv, pi, pb)
}

fn ensure_occlusion_target(device: &wgpu::Device, slot: &mut Option<OcclusionTarget>, size: [u32; 2]) {
    if slot.as_ref().is_some_and(|t| t.size == size) {
        return;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("view_ao"),
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    *slot = Some(OcclusionTarget { _texture: texture, view, size });
}

fn ensure_view_frame_bgs(
    device: &wgpu::Device,
    view: &mut ViewGpu,
    layouts: &Layouts,
    samplers: &Samplers,
    impostors: &Tex2d,
    atmo: &Tex2d,
    env: &Tex2d,
    sky_pictures: &HashMap<String, (Tex2d, [f32; 4], [u32; 4])>,
    sky: Option<&Arc<[String; 7]>>,
) {
    if view.terrain_frame_bg.is_none() {
        view.terrain_frame_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain_frame_bg"),
            layout: &layouts.terrain_frame,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view.terrain_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.linear_clamp) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samplers.linear_repeat) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&samplers.nearest_clamp) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&samplers.shadow_cmp) },
            ],
        }));
    }
    if view.outside_frame_bg.is_none() {
        view.outside_frame_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("outside_frame_bg"),
            layout: &layouts.outside_frame,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view.outside_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.linear_repeat) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samplers.linear_mirror) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&samplers.linear_clamp) },
            ],
        }));
    }
    if view.water_frame_bg.is_none() {
        view.water_frame_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water_frame_bg"),
            layout: &layouts.water_frame,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view.water_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.linear_repeat) },
            ],
        }));
    }
    if view.mesh_frame_bg.is_none() {
        view.mesh_frame_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh_frame_bg"),
            layout: &layouts.mesh_frame,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view.mesh_frame_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.mesh_tex) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samplers.shadow_cmp) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&samplers.linear_repeat) },
            ],
        }));
    }
    if view.impostor_bg.is_none() {
        view.impostor_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("impostor_bg"),
            layout: &layouts.impostor,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view.impostor_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.impostor) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&impostors.view) },
            ],
        }));
    }
    let same = match (&view.sky_shown, sky) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        _ => false,
    };
    if !same {
        view.sky_bg = None;
        view.sky_shown = sky.cloned();
    }
    if view.sky_bg.is_none() {
        let picture = |i: usize| {
            let tex = sky.and_then(|names| sky_pictures.get(&names[i])).map_or(&atmo.view, |p| &p.0.view);
            wgpu::BindGroupEntry { binding: 5 + i as u32, resource: wgpu::BindingResource::TextureView(tex) }
        };
        view.sky_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky_bg"),
            layout: &layouts.sky,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view.sky_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&samplers.linear_clamp) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&samplers.linear_repeat) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&atmo.view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&env.view) },
                picture(0), picture(1), picture(2), picture(3), picture(4), picture(5), picture(6),
            ],
        }));
    }
}

impl GpuState {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_format: wgpu::TextureFormat,
        aniso: u16,
    ) -> Self {
        let limits = device.limits();
        let max_tex = limits.max_texture_dimension_2d;
        let max_array_layers = limits.max_texture_array_layers;
        let bc_supported = device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let wire_supported = device.features().contains(wgpu::Features::POLYGON_MODE_LINE);

        let samplers = Samplers::new(device, aniso);
        let mipgen = MipmapGenerator::new(device);

        // Helpers for BGL construction.
        let bgl_entry_uniform = |binding: u32, vis: wgpu::ShaderStages, dyn_off: bool, min_sz: u64| {
            wgpu::BindGroupLayoutEntry {
                binding,
                visibility: vis,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: dyn_off,
                    min_binding_size: NonZeroU64::new(min_sz),
                },
                count: None,
            }
        };
        let bgl_entry_sampler = |binding: u32, vis: wgpu::ShaderStages, st: wgpu::SamplerBindingType| {
            wgpu::BindGroupLayoutEntry {
                binding,
                visibility: vis,
                ty: wgpu::BindingType::Sampler(st),
                count: None,
            }
        };
        let bgl_entry_tex = |binding: u32, vis: wgpu::ShaderStages, sample_type: wgpu::TextureSampleType, dim: wgpu::TextureViewDimension| {
            wgpu::BindGroupLayoutEntry {
                binding,
                visibility: vis,
                ty: wgpu::BindingType::Texture { sample_type, view_dimension: dim, multisampled: false },
                count: None,
            }
        };
        let f_filt = wgpu::TextureSampleType::Float { filterable: true };
        let f_nofilt = wgpu::TextureSampleType::Float { filterable: false };
        let f_uint = wgpu::TextureSampleType::Uint;
        let f_depth = wgpu::TextureSampleType::Depth;
        let d2 = wgpu::TextureViewDimension::D2;
        let d2_arr = wgpu::TextureViewDimension::D2Array;
        let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let frag = wgpu::ShaderStages::FRAGMENT;

        let terrain_frame = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain_frame_bgl"),
            entries: &[
                bgl_entry_uniform(0, vf, false, std::mem::size_of::<TerrainUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_sampler(2, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_sampler(3, frag, wgpu::SamplerBindingType::NonFiltering),
                bgl_entry_sampler(4, frag, wgpu::SamplerBindingType::Comparison),
            ],
        });
        let terrain_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain_tex_bgl"),
            entries: &[
                bgl_entry_tex(0, vf, f_nofilt, d2),
                bgl_entry_tex(1, frag, f_uint, d2),
                bgl_entry_tex(2, frag, f_uint, d2),
                bgl_entry_tex(3, frag, f_filt, d2),
                bgl_entry_tex(4, frag, f_filt, d2),
                bgl_entry_tex(5, frag, f_filt, d2),
                bgl_entry_tex(6, frag, f_filt, d2_arr),
                bgl_entry_tex(7, frag, f_filt, d2_arr),
                bgl_entry_tex(8, frag, f_depth, d2_arr),
                bgl_entry_tex(9, frag, f_filt, d2),
                bgl_entry_tex(10, frag, f_filt, d2),
                bgl_entry_tex(11, frag, f_filt, d2),
                bgl_entry_tex(12, frag, f_filt, d2),
                bgl_entry_tex(13, frag, f_filt, d2),
            ],
        });
        let terrain_shadow_frame = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain_shadow_frame_bgl"),
            entries: &[bgl_entry_uniform(
                0,
                wgpu::ShaderStages::VERTEX,
                false,
                std::mem::size_of::<TerrainShadowUniforms>() as u64,
            )],
        });
        let terrain_shadow_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain_shadow_tex_bgl"),
            entries: &[bgl_entry_tex(0, wgpu::ShaderStages::VERTEX, f_nofilt, d2)],
        });
        let outside_frame = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outside_frame_bgl"),
            entries: &[
                bgl_entry_uniform(0, vf, false, std::mem::size_of::<OutsideUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_sampler(2, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_sampler(3, frag, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let outside_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outside_tex_bgl"),
            entries: &[
                bgl_entry_tex(0, vf, f_nofilt, d2),
                bgl_entry_tex(1, frag, f_filt, d2),
                bgl_entry_tex(2, frag, f_filt, d2),
                bgl_entry_tex(3, frag, f_filt, d2),
            ],
        });
        let water_frame = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water_frame_bgl"),
            entries: &[
                bgl_entry_uniform(0, vf, false, std::mem::size_of::<WaterUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let water_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water_tex_bgl"),
            entries: &[
                bgl_entry_tex(0, vf, f_nofilt, d2),
                bgl_entry_tex(1, frag, f_filt, d2),
            ],
        });
        let mesh_frame = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh_frame_bgl"),
            entries: &[
                bgl_entry_uniform(0, vf, false, std::mem::size_of::<MeshFrameUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_sampler(2, frag, wgpu::SamplerBindingType::Comparison),
                bgl_entry_sampler(3, frag, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let mesh_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh_tex_bgl"),
            entries: &[
                bgl_entry_tex(0, vf, f_nofilt, d2),
                bgl_entry_tex(1, frag, f_depth, d2_arr),
                bgl_entry_tex(2, frag, f_filt, d2),
                bgl_entry_tex(3, frag, f_filt, d2),
            ],
        });
        let road_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("road_tex_bgl"),
            entries: &[
                bgl_entry_tex(0, vf, f_nofilt, d2),
                bgl_entry_tex(1, frag, f_depth, d2_arr),
                bgl_entry_tex(2, frag, f_filt, d2),
                bgl_entry_tex(3, frag, f_depth, d2),
            ],
        });
        let mesh_draw = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh_draw_bgl"),
            entries: &[bgl_entry_uniform(0, vf, true, std::mem::size_of::<MeshDrawUniforms>() as u64)],
        });
        let mut mat_entries = Vec::with_capacity(16);
        mat_entries.push(bgl_entry_uniform(0, frag, false, std::mem::size_of::<MatUniforms>() as u64));
        for k in 1..=15 {
            mat_entries.push(bgl_entry_tex(k, frag, f_filt, d2));
        }
        let mesh_mat = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh_mat_bgl"),
            entries: &mat_entries,
        });
        let shadow_frame = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_frame_bgl"),
            entries: &[
                bgl_entry_uniform(0, vf, false, std::mem::size_of::<MeshFrameUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let shadow_mat = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_mat_bgl"),
            entries: &[
                bgl_entry_uniform(0, frag, false, std::mem::size_of::<MatUniforms>() as u64),
                bgl_entry_tex(1, frag, f_filt, d2),
            ],
        });
        let impostor_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("impostor_bgl"),
            entries: &[
                bgl_entry_uniform(0, vf, false, std::mem::size_of::<ImpostorUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_tex(2, frag, f_filt, d2_arr),
            ],
        });
        let sky_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky_bgl"),
            entries: &[
                bgl_entry_uniform(0, frag, false, std::mem::size_of::<SkyUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_sampler(2, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_tex(3, frag, f_filt, d2),
                bgl_entry_tex(4, frag, f_filt, d2),
                bgl_entry_tex(5, frag, f_filt, d2),
                bgl_entry_tex(6, frag, f_filt, d2),
                bgl_entry_tex(7, frag, f_filt, d2),
                bgl_entry_tex(8, frag, f_filt, d2),
                bgl_entry_tex(9, frag, f_filt, d2),
                bgl_entry_tex(10, frag, f_filt, d2),
                bgl_entry_tex(11, frag, f_filt, d2),
            ],
        });
        let ao_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ao_bgl"),
            entries: &[
                bgl_entry_uniform(0, frag, false, std::mem::size_of::<AoUniforms>() as u64),
                bgl_entry_tex(1, frag, f_depth, d2),
            ],
        });
        let bloom_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom_bgl"),
            entries: &[
                bgl_entry_uniform(0, frag, false, std::mem::size_of::<BloomUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_tex(2, frag, f_filt, d2),
            ],
        });
        let godrays_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("godrays_bgl"),
            entries: &[
                bgl_entry_uniform(0, frag, false, std::mem::size_of::<GodRaysUniforms>() as u64),
                bgl_entry_tex(1, frag, f_depth, d2),
            ],
        });
        let lum_down_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lum_down_bgl"),
            entries: &[
                bgl_entry_sampler(0, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_tex(1, frag, f_filt, d2),
            ],
        });
        let exposure_adapt_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("exposure_adapt_bgl"),
            entries: &[
                bgl_entry_uniform(0, frag, false, std::mem::size_of::<ExposureUniforms>() as u64),
                bgl_entry_tex(1, frag, f_nofilt, d2),
                bgl_entry_tex(2, frag, f_nofilt, d2),
            ],
        });
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post_bgl"),
            entries: &[
                bgl_entry_uniform(0, frag, false, std::mem::size_of::<PostUniforms>() as u64),
                bgl_entry_sampler(1, frag, wgpu::SamplerBindingType::Filtering),
                bgl_entry_sampler(2, frag, wgpu::SamplerBindingType::NonFiltering),
                bgl_entry_tex(3, frag, f_filt, d2),
                bgl_entry_tex(4, frag, f_filt, d2),
                bgl_entry_tex(5, frag, f_filt, d2),
                bgl_entry_tex(6, frag, f_filt, d2),
                bgl_entry_tex(7, frag, f_nofilt, d2),
            ],
        });

        let layouts = Layouts {
            terrain_frame,
            terrain_tex,
            terrain_shadow_frame,
            terrain_shadow_tex,
            outside_frame,
            outside_tex,
            water_frame,
            water_tex,
            mesh_frame,
            mesh_tex,
            road_tex,
            mesh_draw,
            mesh_mat,
            shadow_frame,
            shadow_mat,
            impostor: impostor_bgl,
            sky: sky_bgl,
            ao: ao_bgl,
            bloom: bloom_bgl,
            godrays: godrays_bgl,
            lum_down: lum_down_bgl,
            exposure_adapt: exposure_adapt_bgl,
            post: post_bgl,
        };

        // Compile shader modules.
        let mk_mod = |label, src: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let terrain_mod = mk_mod("terrain_shader", &terrain_wgsl());
        let terrain_shadow_mod = mk_mod("terrain_shadow_shader", &terrain_shadow_wgsl());
        let outside_mod = mk_mod("outside_shader", &outside_wgsl());
        let water_mod = mk_mod("water_shader", &water_wgsl());
        let mesh_mod = mk_mod("mesh_shader", &mesh_wgsl());
        let road_project_mod = mk_mod("road_project_shader", &road_project_wgsl());
        let shadow_mod = mk_mod("shadow_shader", &shadow_wgsl());
        let impostor_mod = mk_mod("impostor_shader", &impostor_wgsl());
        let sky_mod = mk_mod("sky_shader", SKY_WGSL);
        let ao_mod = mk_mod("ao_shader", AO_WGSL);
        let bloom_pre_mod = mk_mod("bloom_pre_shader", BLOOM_PRE_WGSL);
        let bloom_down_mod = mk_mod("bloom_down_shader", BLOOM_DOWN_WGSL);
        let bloom_up_mod = mk_mod("bloom_up_shader", BLOOM_UP_WGSL);
        let godrays_mod = mk_mod("godrays_shader", GODRAYS_WGSL);
        let lum_down_mod = mk_mod("lum_down_shader", LUM_DOWN_WGSL);
        let exposure_adapt_mod = mk_mod("exposure_adapt_shader", EXPOSURE_ADAPT_WGSL);
        let post_mod = mk_mod("post_shader", POST_WGSL);

        // Vertex buffer layouts.
        let pos2_layout = wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            }],
        };
        let patch_inst_layout = wgpu::VertexBufferLayout {
            array_stride: 16,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 1,
            }],
        };
        let mesh_vert_layout = wgpu::VertexBufferLayout {
            array_stride: 40,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 32, shader_location: 7 },
            ],
        };
        let mesh_inst_layout = wgpu::VertexBufferLayout {
            array_stride: 64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 3 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 4 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 5 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 6 },
            ],
        };
        let prism_vert_layout = wgpu::VertexBufferLayout {
            array_stride: 96,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 7 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 8 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 9 },
            ],
        };
        let imp_inst_layout = wgpu::VertexBufferLayout {
            array_stride: 32,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 2 },
            ],
        };

        // Main 3D render target is linear HDR `Rgba16Float`.
        let rgba_target = |blend| Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba16Float,
            blend,
            write_mask: wgpu::ColorWrites::ALL,
        });
        let depth_rw = |write: bool, compare: wgpu::CompareFunction, bias: wgpu::DepthBiasState| {
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: write,
                depth_compare: compare,
                stencil: wgpu::StencilState::default(),
                bias,
            })
        };

        let terrain_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain_pl"),
            bind_group_layouts: &[&layouts.terrain_frame, &layouts.terrain_tex],
            push_constant_ranges: &[],
        });
        let make_terrain_pipe = |poly: wgpu::PolygonMode, label| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&terrain_pl),
                vertex: wgpu::VertexState {
                    module: &terrain_mod,
                    entry_point: Some("vs_main"),
                    buffers: &[pos2_layout.clone(), patch_inst_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &terrain_mod,
                    entry_point: Some("fs_main"),
                    targets: &[rgba_target(None)],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    polygon_mode: poly,
                    ..Default::default()
                },
                depth_stencil: depth_rw(true, wgpu::CompareFunction::LessEqual, Default::default()),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let terrain_fill = make_terrain_pipe(wgpu::PolygonMode::Fill, "terrain_fill");
        let terrain_wire = if wire_supported {
            make_terrain_pipe(wgpu::PolygonMode::Line, "terrain_wire")
        } else {
            make_terrain_pipe(wgpu::PolygonMode::Fill, "terrain_wire_fallback")
        };

        let terrain_shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain_shadow_pl"),
            bind_group_layouts: &[&layouts.terrain_shadow_frame, &layouts.terrain_shadow_tex],
            push_constant_ranges: &[],
        });
        let terrain_shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain_shadow"),
            layout: Some(&terrain_shadow_pl),
            vertex: wgpu::VertexState {
                module: &terrain_shadow_mod,
                entry_point: Some("vs_main"),
                buffers: &[pos2_layout.clone(), patch_inst_layout.clone()],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: Default::default(),
            depth_stencil: depth_rw(
                true,
                wgpu::CompareFunction::LessEqual,
                wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
            ),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let outside_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("outside_pl"),
            bind_group_layouts: &[&layouts.outside_frame, &layouts.outside_tex],
            push_constant_ranges: &[],
        });
        let make_outside_pipe = |poly: wgpu::PolygonMode, label| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&outside_pl),
                vertex: wgpu::VertexState {
                    module: &outside_mod,
                    entry_point: Some("vs_main"),
                    buffers: &[pos2_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &outside_mod,
                    entry_point: Some("fs_main"),
                    targets: &[rgba_target(None)],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    polygon_mode: poly,
                    ..Default::default()
                },
                depth_stencil: depth_rw(true, wgpu::CompareFunction::LessEqual, Default::default()),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let outside_fill = make_outside_pipe(wgpu::PolygonMode::Fill, "outside_fill");
        let outside_wire = if wire_supported {
            make_outside_pipe(wgpu::PolygonMode::Line, "outside_wire")
        } else {
            make_outside_pipe(wgpu::PolygonMode::Fill, "outside_wire_fallback")
        };

        let water_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water_pl"),
            bind_group_layouts: &[&layouts.water_frame, &layouts.water_tex],
            push_constant_ranges: &[],
        });
        let water_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("water"),
            layout: Some(&water_pl),
            vertex: wgpu::VertexState {
                module: &water_mod,
                entry_point: Some("vs_main"),
                buffers: &[pos2_layout.clone()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &water_mod,
                entry_point: Some("fs_main"),
                targets: &[rgba_target(Some(wgpu::BlendState::ALPHA_BLENDING))],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: depth_rw(false, wgpu::CompareFunction::LessEqual, Default::default()),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let mesh_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh_pl"),
            bind_group_layouts: &[&layouts.mesh_frame, &layouts.mesh_tex, &layouts.mesh_draw, &layouts.mesh_mat],
            push_constant_ranges: &[],
        });
        let make_mesh_pipe = |label, write_z, blend: Option<wgpu::BlendState>, bias| {
            let constants = HashMap::from([("marks_leaves".to_string(), blend.is_none() as u8 as f64)]);
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&mesh_pl),
                vertex: wgpu::VertexState {
                    module: &mesh_mod,
                    entry_point: Some("vs_main"),
                    buffers: &[mesh_vert_layout.clone(), mesh_inst_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &mesh_mod,
                    entry_point: Some("fs_main"),
                    targets: &[rgba_target(blend)],
                    compilation_options: wgpu::PipelineCompilationOptions { constants: &constants, ..Default::default() },
                }),
                primitive: Default::default(),
                depth_stencil: depth_rw(write_z, wgpu::CompareFunction::LessEqual, bias),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let decal_bias = wgpu::DepthBiasState { constant: -2, slope_scale: -2.0, clamp: 0.0 };
        let add_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let mesh_opaque = make_mesh_pipe("mesh_opaque", true, None, Default::default());
        let mesh_decal = make_mesh_pipe("mesh_decal", false, Some(wgpu::BlendState::ALPHA_BLENDING), decal_bias);
        let mesh_blend_alpha = make_mesh_pipe("mesh_blend_alpha", false, Some(wgpu::BlendState::ALPHA_BLENDING), decal_bias);
        let mesh_blend_add = make_mesh_pipe("mesh_blend_add", false, Some(add_blend), decal_bias);
        let mesh_water = make_mesh_pipe("mesh_water", false, Some(wgpu::BlendState::ALPHA_BLENDING), Default::default());
        let mesh_box_alpha = make_mesh_pipe("mesh_box_alpha", true, Some(wgpu::BlendState::ALPHA_BLENDING), Default::default());

        // C1 Terrain-Depth Projected Road & Ground-Decal Pipeline:
        // Draws closed vertical prism back faces (`CullMode::Front`, `GreaterEqual` against terrain
        // depth, no depth write), alpha-blending RGB while preserving terrain's ambient share in A.
        let road_project_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("road_project_pl"),
            bind_group_layouts: &[&layouts.mesh_frame, &layouts.road_tex, &layouts.mesh_draw, &layouts.mesh_mat],
            push_constant_ranges: &[],
        });
        let road_project_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let road_project = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("road_project"),
            layout: Some(&road_project_pl),
            vertex: wgpu::VertexState {
                module: &road_project_mod,
                entry_point: Some("vs_main"),
                buffers: &[prism_vert_layout, mesh_inst_layout.clone()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &road_project_mod,
                entry_point: Some("fs_main"),
                targets: &[rgba_target(Some(road_project_blend))],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: depth_rw(false, wgpu::CompareFunction::GreaterEqual, Default::default()),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_pl"),
            bind_group_layouts: &[&layouts.shadow_frame, &layouts.shadow_mat],
            push_constant_ranges: &[],
        });
        let shadow_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &shadow_mod,
                entry_point: Some("vs_main"),
                buffers: &[mesh_vert_layout, mesh_inst_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shadow_mod,
                entry_point: Some("fs_main"),
                targets: &[],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: depth_rw(true, wgpu::CompareFunction::LessEqual, Default::default()),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let impostor_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("impostor_pl"),
            bind_group_layouts: &[&layouts.impostor],
            push_constant_ranges: &[],
        });
        let impostor_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("impostor"),
            layout: Some(&impostor_pl),
            vertex: wgpu::VertexState {
                module: &impostor_mod,
                entry_point: Some("vs_main"),
                buffers: &[pos2_layout, imp_inst_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &impostor_mod,
                entry_point: Some("fs_main"),
                targets: &[rgba_target(None)],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: depth_rw(true, wgpu::CompareFunction::LessEqual, Default::default()),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky_pl"),
            bind_group_layouts: &[&layouts.sky],
            push_constant_ranges: &[],
        });
        let sky_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&sky_pl),
            vertex: wgpu::VertexState {
                module: &sky_mod,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sky_mod,
                entry_point: Some("fs_main"),
                targets: &[rgba_target(None)],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: depth_rw(false, wgpu::CompareFunction::Always, Default::default()),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let ao_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ao_pl"),
            bind_group_layouts: &[&layouts.ao],
            push_constant_ranges: &[],
        });
        let ao_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ao"),
            layout: Some(&ao_pl),
            vertex: wgpu::VertexState {
                module: &ao_mod,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &ao_mod,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rg16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let bloom_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bloom_pl"),
            bind_group_layouts: &[&layouts.bloom],
            push_constant_ranges: &[],
        });
        let make_fs_pipe = |label, pl: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pl),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let additive_one = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let bloom_pre = make_fs_pipe("bloom_pre", &bloom_pl, &bloom_pre_mod, wgpu::TextureFormat::Rgba16Float, None);
        let bloom_down = make_fs_pipe("bloom_down", &bloom_pl, &bloom_down_mod, wgpu::TextureFormat::Rgba16Float, None);
        let bloom_up = make_fs_pipe(
            "bloom_up",
            &bloom_pl,
            &bloom_up_mod,
            wgpu::TextureFormat::Rgba16Float,
            Some(additive_one),
        );
        let godrays_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("godrays_pl"),
            bind_group_layouts: &[&layouts.godrays],
            push_constant_ranges: &[],
        });
        let godrays_pipe = make_fs_pipe("godrays", &godrays_pl, &godrays_mod, wgpu::TextureFormat::Rgba16Float, None);
        let lum_down_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lum_down_pl"),
            bind_group_layouts: &[&layouts.lum_down],
            push_constant_ranges: &[],
        });
        let lum_down_pipe = make_fs_pipe("lum_down", &lum_down_pl, &lum_down_mod, wgpu::TextureFormat::R16Float, None);
        let exp_adapt_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("exp_adapt_pl"),
            bind_group_layouts: &[&layouts.exposure_adapt],
            push_constant_ranges: &[],
        });
        let exposure_adapt_pipe = make_fs_pipe(
            "exposure_adapt",
            &exp_adapt_pl,
            &exposure_adapt_mod,
            wgpu::TextureFormat::R16Float,
            None,
        );

        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post_pl"),
            bind_group_layouts: &[&layouts.post],
            push_constant_ranges: &[],
        });
        let post_pipe = Arc::new(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post"),
            layout: Some(&post_pl),
            vertex: wgpu::VertexState {
                module: &post_mod,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &post_mod,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        }));

        let pipelines = Pipelines {
            terrain_fill,
            terrain_wire,
            terrain_shadow,
            outside_fill,
            outside_wire,
            water: water_pipe,
            mesh_opaque,
            mesh_decal,
            mesh_blend_alpha,
            mesh_blend_add,
            mesh_water,
            mesh_box_alpha,
            road_project,
            shadow: shadow_pipe,
            impostor: impostor_pipe,
            sky: sky_pipe,
            ao: ao_pipe,
            bloom_pre,
            bloom_down,
            bloom_up,
            godrays: godrays_pipe,
            lum_down: lum_down_pipe,
            exposure_adapt: exposure_adapt_pipe,
            post: post_pipe,
        };

        // Build static geometry buffers.
        let make_static = |label, usage: wgpu::BufferUsages, data: &[u8]| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: data.len().max(4) as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buf, 0, data);
            buf
        };

        // Patch grid.
        let n = PATCH as u32;
        let mut p_verts = Vec::with_capacity(((n + 1) * (n + 1) * 2) as usize);
        for z in 0..=n {
            for x in 0..=n {
                p_verts.push(x as f32);
                p_verts.push(z as f32);
            }
        }
        let mut p_idx = Vec::with_capacity((n * n * 6) as usize);
        for z in 0..n {
            for x in 0..n {
                let a = z * (n + 1) + x;
                let (b, c, d) = (a + 1, a + n + 1, a + n + 2);
                p_idx.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        let patch_vbo = make_static("patch_vbo", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&p_verts));
        let patch_ebo = make_static("patch_ebo", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&p_idx));
        let patch_index_count = p_idx.len() as u32;

        // Quad.
        let quad: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let quad_vbo = make_static("quad_vbo", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&quad));

        // Sea grid.
        const SEA: u32 = 360;
        let mut sea_v = Vec::with_capacity(((SEA + 1) * (SEA + 1) * 2) as usize);
        let mut sea_i = Vec::with_capacity((SEA * SEA * 6) as usize);
        for y in 0..=SEA {
            for x in 0..=SEA {
                sea_v.extend_from_slice(&[x as f32 / SEA as f32, y as f32 / SEA as f32]);
                if x < SEA && y < SEA {
                    let at = y * (SEA + 1) + x;
                    sea_i.extend_from_slice(&[at, at + 1, at + SEA + 1, at + 1, at + SEA + 2, at + SEA + 1]);
                }
            }
        }
        let sea_vbo = make_static("sea_vbo", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&sea_v));
        let sea_ebo = make_static("sea_ebo", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&sea_i));
        let sea_index_count = sea_i.len() as u32;

        // Outside skirt.
        const RINGS: u32 = 48;
        const SIDE_SEGS: u32 = 64;
        const PERIM: u32 = SIDE_SEGS * 4;
        let mut out_v = Vec::with_capacity(((RINGS + 1) * PERIM * 2) as usize);
        let mut out_i = Vec::with_capacity((RINGS * PERIM * 6) as usize);
        for r in 0..=RINGS {
            let t = r as f32 / RINGS as f32;
            let dist = t * t * 2.5;
            for s in 0..PERIM {
                let side = s / SIDE_SEGS;
                let u = (s % SIDE_SEGS) as f32 / SIDE_SEGS as f32;
                let (ex, ez) = match side {
                    0 => (u, 0.0),
                    1 => (1.0, u),
                    2 => (1.0 - u, 1.0),
                    _ => (0.0, 1.0 - u),
                };
                let (dx, dz) = (ex - 0.5, ez - 0.5);
                out_v.push(ex + dx * 2.0 * dist);
                out_v.push(ez + dz * 2.0 * dist);
            }
        }
        for r in 0..RINGS {
            let row0 = r * PERIM;
            let row1 = (r + 1) * PERIM;
            for s in 0..PERIM {
                let sn = (s + 1) % PERIM;
                let (a, b, c, d) = (row0 + s, row0 + sn, row1 + s, row1 + sn);
                out_i.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        let outside_vbo = make_static("outside_vbo", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&out_v));
        let outside_ebo = make_static("outside_ebo", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&out_i));
        let outside_index_count = out_i.len() as u32;

        // Unit box.
        let mut box_v: Vec<f32> = Vec::new();
        let mut box_i: Vec<u32> = Vec::new();
        let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
            ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ];
        for (n, u, v) in faces {
            let base = (box_v.len() / 10) as u32;
            for (s, t) in [(-0.5f32, -0.5f32), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                let p = [n[0] * 0.5 + u[0] * s + v[0] * t, n[1] * 0.5 + u[1] * s + v[1] * t + 0.5, n[2] * 0.5 + u[2] * s + v[2] * t];
                box_v.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2], 0.0, 0.0, 0.0, 0.0]);
            }
            box_i.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
        }
        let box_vbo = make_static("box_vbo", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&box_v));
        let box_ebo = make_static("box_ebo", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&box_i));

        // Unit cylinder (radius 1, y in 0..=1): side wall first so hollow rings draw `0..cyl_side_index_count`,
        // followed by top and bottom caps for solid/translucent volumes (`0..cyl_index_count`).
        const CYL_SEG: u32 = 32;
        let mut cyl_v: Vec<f32> = Vec::new();
        let mut cyl_i: Vec<u32> = Vec::new();
        for k in 0..=CYL_SEG {
            let a = k as f32 * std::f32::consts::TAU / CYL_SEG as f32;
            let (s, c) = a.sin_cos();
            cyl_v.extend_from_slice(&[c, 0.0, s, c, 0.0, s, 0.0, 0.0, 0.0, 0.0]);
            cyl_v.extend_from_slice(&[c, 1.0, s, c, 0.0, s, 0.0, 0.0, 0.0, 0.0]);
        }
        for k in 0..CYL_SEG {
            let b0 = k * 2;
            let t0 = b0 + 1;
            let b1 = b0 + 2;
            let t1 = b0 + 3;
            cyl_i.extend_from_slice(&[b0, t0, b1, b1, t0, t1]);
        }
        let cyl_side_index_count = cyl_i.len() as u32;
        // Top cap (y = 1, normal +Y)
        let top_center = (cyl_v.len() / 10) as u32;
        cyl_v.extend_from_slice(&[0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let top_ring = (cyl_v.len() / 10) as u32;
        for k in 0..CYL_SEG {
            let a = k as f32 * std::f32::consts::TAU / CYL_SEG as f32;
            let (s, c) = a.sin_cos();
            cyl_v.extend_from_slice(&[c, 1.0, s, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        }
        for k in 0..CYL_SEG {
            let kn = (k + 1) % CYL_SEG;
            cyl_i.extend_from_slice(&[top_center, top_ring + k, top_ring + kn]);
        }
        // Bottom cap (y = 0, normal -Y)
        let bot_center = (cyl_v.len() / 10) as u32;
        cyl_v.extend_from_slice(&[0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let bot_ring = (cyl_v.len() / 10) as u32;
        for k in 0..CYL_SEG {
            let a = k as f32 * std::f32::consts::TAU / CYL_SEG as f32;
            let (s, c) = a.sin_cos();
            cyl_v.extend_from_slice(&[c, 0.0, s, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        }
        for k in 0..CYL_SEG {
            let kn = (k + 1) % CYL_SEG;
            cyl_i.extend_from_slice(&[bot_center, bot_ring + kn, bot_ring + k]);
        }
        let cyl_index_count = cyl_i.len() as u32;
        let cyl_vbo = make_static("cyl_vbo", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&cyl_v));
        let cyl_ebo = make_static("cyl_ebo", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&cyl_i));

        // Fallback textures.
        let fallback_white = Tex2d::from_rgba8(device, queue, &mipgen, encoder, "fb_white", 1, 1, &[255, 255, 255, 255], false);
        let ripples_tex = Tex2d::from_rgba8(device, queue, &mipgen, encoder, "ripples", 256, 256, &ripples::picture(256), true);
        let fallback_gray = Tex2d::from_rgba8(device, queue, &mipgen, encoder, "fb_gray", 1, 1, &[128, 128, 128, 255], false);
        let fallback_flat = Tex2d::from_rgba8(device, queue, &mipgen, encoder, "fb_flat", 1, 1, &[128, 128, 255, 255], false);
        let fallback_clear = Tex2d::from_rgba8(device, queue, &mipgen, encoder, "fb_clear", 1, 1, &[0, 0, 0, 0], false);
        let fallback_dtsmdi = Tex2d::from_rgba8(device, queue, &mipgen, encoder, "fb_dtsmdi", 1, 1, &[128, 0, 255, 255], false);

        let fallback_height = Tex2d::empty(
            device,
            "fb_height",
            1,
            1,
            wgpu::TextureFormat::R32Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            1,
            1,
        );
        queue.write_texture(
            fallback_height.tex.as_image_copy(),
            bytemuck::cast_slice(&[0.0f32]),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );

        let fallback_uint = Tex2d::empty(
            device,
            "fb_uint",
            1,
            1,
            wgpu::TextureFormat::R8Uint,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            1,
            1,
        );
        queue.write_texture(
            fallback_uint.tex.as_image_copy(),
            &[0u8],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );

        let fallback_r8 = Tex2d::empty(
            device,
            "fb_r8",
            1,
            1,
            wgpu::TextureFormat::R8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            1,
            1,
        );
        queue.write_texture(
            fallback_r8.tex.as_image_copy(),
            &[0u8],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );

        let fallback_shadow = Tex2d::empty(
            device,
            "fb_shadow_csm",
            1,
            1,
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            1,
            3,
        );
        for layer in 0..3u32 {
            let lv = fallback_shadow.tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            });
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear_fb_shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &lv,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }

        let fallback_exp = Tex2d::empty(
            device,
            "fb_exp",
            1,
            1,
            wgpu::TextureFormat::R16Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            1,
            1,
        );
        let one_f16: u16 = 0x3C00;
        queue.write_texture(
            fallback_exp.tex.as_image_copy(),
            bytemuck::bytes_of(&one_f16),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );

        // Default material uniform buffer for unit boxes & untextured preview passes.
        let default_mat_u = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("default_mat_u"),
            size: std::mem::size_of::<MatUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut def_swz = [[0u32; 4]; 15];
        for s in &mut def_swz {
            *s = [0, 1, 2, 3];
        }
        let def_u_val = MatUniforms {
            xf: [[0.0; 4]; 15],
            xo: [[0.0; 4]; 15],
            mc: [[0.0; 4]; 5],
            inv: [[0.0; 4]; 15],
            swizzle: def_swz,
            top_f0: [-1.0, 0.0, 0.0, 0.0],
            power_cut: [0.0; 4],
            mode_tex: [0, 0, 0, 0],
        };
        queue.write_buffer(&default_mat_u, 0, bytemuck::bytes_of(&def_u_val));
        let mut def_entries = Vec::with_capacity(16);
        def_entries.push(wgpu::BindGroupEntry { binding: 0, resource: default_mat_u.as_entire_binding() });
        for k in 1..=15 {
            def_entries.push(wgpu::BindGroupEntry {
                binding: k,
                resource: wgpu::BindingResource::TextureView(&fallback_gray.view),
            });
        }
        let default_mat_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("default_mat_bg"),
            layout: &layouts.mesh_mat,
            entries: &def_entries,
        });

        let palette_data = vec![128u8; 256 * 2 * 4];
        let palette = Tex2d::from_rgba8(device, queue, &mipgen, encoder, "palette", 256, 2, &palette_data, false);
        let layers = Tex2d::empty(
            device,
            "layers",
            512,
            512,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            mip_level_count(512, 512),
            64,
        );
        let layer_normals = Tex2d::empty(
            device,
            "layer_normals",
            512,
            512,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            mip_level_count(512, 512),
            64,
        );
        let imp_layers = (IMPOSTOR_LAYERS as u32).min(max_array_layers);
        let impostors = Tex2d::empty(
            device,
            "impostors",
            IMPOSTOR_SIZE as u32,
            IMPOSTOR_SIZE as u32,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count(IMPOSTOR_SIZE as u32, IMPOSTOR_SIZE as u32),
            imp_layers,
        );

        Self {
            _target_format: target_format,
            layouts,
            pipelines,
            samplers,
            mipgen,
            max_tex,
            max_array_layers: imp_layers,
            bc_supported,
            patch_vbo,
            patch_ebo,
            patch_index_count,
            sea_vbo,
            sea_ebo,
            sea_index_count,
            outside_vbo,
            outside_ebo,
            outside_index_count,
            box_vbo,
            box_ebo,
            cyl_vbo,
            cyl_ebo,
            cyl_side_index_count,
            cyl_index_count,
            quad_vbo,
            fallback_white,
            fallback_gray,
            fallback_flat,
            fallback_clear,
            fallback_dtsmdi,
            fallback_height,
            fallback_uint,
            fallback_r8,
            fallback_shadow,
            fallback_exp,
            _default_mat_u: default_mat_u,
            default_mat_bg,
            height: None,
            size: [0.0; 2],
            cell: 1.0,
            mask: None,
            mask_size: [1.0, 1.0],
            holes: None,
            sat: None,
            detail: None,
            detail_rect: [0.0, 0.0, 1.0, 1.0],
            has_sat: false,
            sat_mips_dirty: false,
            last_sat_mip: 0.0,
            palette,
            layers,
            layer_normals,
            impostors,
            flow: None,
            density: None,
            loot_heat: None,
            overlay: None,
            mid_detail_tex: None,
            terrain_normal_tex: None,
            env_tex: None,
            ripples_tex,
            atmosphere_tex: None,
            sky_pictures: HashMap::new(),
            outside_sat_tex: None,
            outside_tex: None,
            outside_nopx_tex: None,
            terrain_tex_bg: None,
            terrain_shadow_tex_bg: None,
            outside_tex_bg: None,
            water_tex_bg: None,
            mesh_tex_bg: None,
            scene_tex_rev: 1,
            shadow_map: None,
            shadow_layer_views: None,
            shadow_alloc: 0,
            shadow_valid: false,
            shadow_drawn: None,
            shadow_light: None,
            models: HashMap::new(),
            shared: HashMap::new(),
            shared_use: HashMap::new(),
            next_impostor: 0,
            gpu_bytes: 0,
            gpu_auto: 0,
            last_trim: 0.0,
            evictions_total: 0,
            views: HashMap::new(),
        }
    }

    fn ensure_scene_bind_groups(&mut self, device: &wgpu::Device) {
        let height_view = &self.height.as_ref().unwrap_or(&self.fallback_height).view;
        let mask_view = &self.mask.as_ref().unwrap_or(&self.fallback_uint).view;
        let holes_view = &self.holes.as_ref().unwrap_or_else(|| self.mask.as_ref().unwrap_or(&self.fallback_uint)).view;
        let sat_view = &self.sat.as_ref().unwrap_or(&self.palette).view;
        let detail_view = &self.detail.as_ref().unwrap_or(&self.palette).view;
        let shadow_view = &self.shadow_map.as_ref().unwrap_or(&self.fallback_shadow).view;
        let flow_view = &self.flow.as_ref().unwrap_or(&self.fallback_r8).view;
        let density_view = &self.density.as_ref().unwrap_or(&self.fallback_r8).view;
        let loot_view = &self.overlay.as_ref().or(self.loot_heat.as_ref()).unwrap_or(&self.fallback_r8).view;
        let mid_view = &self.mid_detail_tex.as_ref().unwrap_or(&self.palette).view;
        let tnorm_view = &self.terrain_normal_tex.as_ref().unwrap_or(&self.palette).view;
        let env_view = &self.env_tex.as_ref().unwrap_or(&self.fallback_gray).view;
        let out_sat_view = &self.outside_sat_tex.as_ref().unwrap_or(&self.palette).view;
        let out_tex_view = &self.outside_tex.as_ref().unwrap_or(&self.palette).view;
        let out_nopx_view = &self.outside_nopx_tex.as_ref().unwrap_or(&self.palette).view;

        if self.terrain_tex_bg.is_none() {
            self.terrain_tex_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("terrain_tex_bg"),
                layout: &self.layouts.terrain_tex,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(height_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(mask_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(holes_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(sat_view) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(detail_view) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&self.palette.view) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&self.layers.view) },
                    wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&self.layer_normals.view) },
                    wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(shadow_view) },
                    wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(flow_view) },
                    wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(density_view) },
                    wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(loot_view) },
                    wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(mid_view) },
                    wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::TextureView(tnorm_view) },
                ],
            }));
        }
        if self.terrain_shadow_tex_bg.is_none() {
            self.terrain_shadow_tex_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("terrain_shadow_tex_bg"),
                layout: &self.layouts.terrain_shadow_tex,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(height_view),
                }],
            }));
        }
        if self.outside_tex_bg.is_none() {
            self.outside_tex_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("outside_tex_bg"),
                layout: &self.layouts.outside_tex,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(height_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(out_sat_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(out_tex_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(out_nopx_view) },
                ],
            }));
        }
        if self.water_tex_bg.is_none() {
            self.water_tex_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("water_tex_bg"),
                layout: &self.layouts.water_tex,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(height_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.ripples_tex.view) },
                ],
            }));
        }
        if self.mesh_tex_bg.is_none() {
            self.mesh_tex_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mesh_tex_bg"),
                layout: &self.layouts.mesh_tex,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(height_view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shadow_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(env_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&self.ripples_tex.view) },
                ],
            }));
        }
    }
}

fn viewport_size_px(rect: egui::Rect, sd: &egui_wgpu::ScreenDescriptor) -> [u32; 2] {
    let ppp = sd.pixels_per_point;
    let w = ((rect.max.x * ppp).round() - (rect.min.x * ppp).round()).max(1.0) as u32;
    let h = ((rect.max.y * ppp).round() - (rect.min.y * ppp).round()).max(1.0) as u32;
    [w, h]
}

struct PreparedBlit {
    pipeline: Arc<wgpu::RenderPipeline>,
    bind_group: wgpu::BindGroup,
}

struct ViewCallback {
    renderer: Arc<Mutex<Renderer>>,
    frame: Frame,
    rect: egui::Rect,
    prepared: Mutex<Option<PreparedBlit>>,
}

impl egui_wgpu::CallbackTrait for ViewCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let target_format = callback_resources
            .get::<TargetFormat>()
            .map_or(wgpu::TextureFormat::Bgra8Unorm, |t| t.0);
        let vp_size = viewport_size_px(self.rect, screen_descriptor);
        if let Ok(mut r) = self.renderer.lock() {
            if let Some((pipeline, bind_group)) = r.prepare_view(
                device,
                queue,
                egui_encoder,
                target_format,
                &self.frame,
                vp_size,
            ) {
                if let Ok(mut p) = self.prepared.lock() {
                    *p = Some(PreparedBlit { pipeline, bind_group });
                }
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        _callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Ok(mut p) = self.prepared.lock() {
            if let Some(prep) = p.take() {
                render_pass.set_pipeline(&prep.pipeline);
                render_pass.set_bind_group(0, &prep.bind_group, &[]);
                render_pass.draw(0..3, 0..1);
            }
        }
    }
}

struct PreviewCallback {
    renderer: Arc<Mutex<Renderer>>,
    frame: ModelPreviewFrame,
    rect: egui::Rect,
    prepared: Mutex<Option<PreparedBlit>>,
}

impl egui_wgpu::CallbackTrait for PreviewCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let target_format = callback_resources
            .get::<TargetFormat>()
            .map_or(wgpu::TextureFormat::Bgra8Unorm, |t| t.0);
        let vp_size = viewport_size_px(self.rect, screen_descriptor);
        if let Ok(mut r) = self.renderer.lock() {
            if let Some((pipeline, bind_group)) = r.prepare_model_preview(
                device,
                queue,
                egui_encoder,
                target_format,
                &self.frame,
                vp_size,
            ) {
                if let Ok(mut p) = self.prepared.lock() {
                    *p = Some(PreparedBlit { pipeline, bind_group });
                }
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        _callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Ok(mut p) = self.prepared.lock() {
            if let Some(prep) = p.take() {
                render_pass.set_pipeline(&prep.pipeline);
                render_pass.set_bind_group(0, &prep.bind_group, &[]);
                render_pass.draw(0..3, 0..1);
            }
        }
    }
}

pub fn preview_callback(r: Arc<Mutex<Renderer>>, frame: ModelPreviewFrame) -> egui::PaintCallback {
    let rect = frame.view.rect;
    egui_wgpu::Callback::new_paint_callback(
        rect,
        PreviewCallback {
            renderer: r,
            frame,
            rect,
            prepared: Mutex::new(None),
        },
    )
}

/// Draws nothing: gives back the memory of the card that a closed project used.
struct LetGoCallback(Arc<Mutex<Renderer>>);

impl egui_wgpu::CallbackTrait for LetGoCallback {
    fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, _screen: &egui_wgpu::ScreenDescriptor, encoder: &mut wgpu::CommandEncoder, resources: &mut egui_wgpu::CallbackResources) -> Vec<wgpu::CommandBuffer> {
        let format = resources.get::<TargetFormat>().map_or(wgpu::TextureFormat::Bgra8Unorm, |t| t.0);
        if let Ok(mut r) = self.0.lock() {
            r.let_go(device, queue, encoder, format);
        }
        Vec::new()
    }
    fn paint(&self, _info: egui::PaintCallbackInfo, _pass: &mut wgpu::RenderPass<'static>, _resources: &egui_wgpu::CallbackResources) {}
}

/// For a window without a project; see [`Renderer::let_go`].
pub fn let_go_callback(r: Arc<Mutex<Renderer>>, rect: egui::Rect) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(rect, LetGoCallback(r))
}

pub fn callback(r: Arc<Mutex<Renderer>>, frame: Frame) -> egui::PaintCallback {
    let rect = frame.view.rect;
    egui_wgpu::Callback::new_paint_callback(
        rect,
        ViewCallback {
            renderer: r,
            frame,
            rect,
            prepared: Mutex::new(None),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_budget_scales_with_vram() {
        const GB: u64 = 1 << 30;
        assert_eq!(model_budget(0), (GB * 3 / 2) as usize);
        assert_eq!(model_budget(4 * GB), (GB * 5 / 2) as usize);
        assert_eq!(model_budget(8 * GB), (GB * 13 / 2) as usize);
        // 12 GB reserves 18% (~2.16 GB) -> ~9.84 GB usable instead of 8 GB.
        let b12 = model_budget(12 * GB);
        assert!(b12 > (9 * GB) as usize && b12 < (10 * GB) as usize, "got {b12}");
        // 16 GB reserves 2.5 GB -> 13.5 GB usable.
        assert_eq!(model_budget(16 * GB), (16 * GB - GB * 5 / 2) as usize);
        // 24 GB reserves 2.5 GB -> 21.5 GB usable.
        assert_eq!(model_budget(24 * GB), (24 * GB - GB * 5 / 2) as usize);
    }

    #[test]
    fn bytes_taken_aligns_to_64k() {
        assert_eq!(bytes_taken(0), 0);
        assert_eq!(bytes_taken(1), 65_536);
        assert_eq!(bytes_taken(65_536), 65_536);
        assert_eq!(bytes_taken(5 * 1024 * 1024 + 123), 5 * 1024 * 1024 + 65_536);
    }
}
