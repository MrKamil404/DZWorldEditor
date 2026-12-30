//! WGSL shaders and Pod-aligned uniform structs for the WGPU HDR renderer.
//!
//! Pipeline architecture (matching DayZ Enfusion/RV):
//! - Main 3D render target is linear HDR `Rgba16Float` (`.rgb` = linear HDR radiance,
//!   `.a` = ambient-light share for ambient-only HBAO+ modulation).
//! - 3-cascade CSM shadow map (`Depth32Float`, 3 array layers) including terrain self-shadowing.
//! - C1 terrain-depth projection pass renders roads and ground decals directly onto the
//!   terrain depth buffer immediately after terrain, eliminating terrain poke-through and Z-fighting.
//! - Post-processing stack: HBAO+ (ambient-only), 5-level HDR Bloom (`glow.emat`),
//!   screen-space GodRays (`godrayssun.emat`), GPU 1×1 Auto-Exposure (`EVMin`/`EVMax`),
//!   Hable Filmic Tonemapping (`glow.emat` + `PPEGlow.c`), linear→sRGB, and FXAA.
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct TerrainUniforms {
    pub vp: [f32; 16],
    pub lights: [[f32; 16]; 3],
    /// xyz = cascade split distances (m), w = unused
    pub csm_splits: [f32; 4],
    /// xyz = per-cascade depth biases, w = unused
    pub csm_biases: [f32; 4],
    /// xyz = cam, w = cell
    pub cam_cell: [f32; 4],
    /// xyz = eye, w = world
    pub eye_world: [f32; 4],
    /// xyz = sun, w = fog
    pub sun_fog: [f32; 4],
    /// xyz = sun_col (linear HDR), w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb (linear HDR), w = haze_fog
    pub amb_haze: [f32; 4],
    /// xyz = ground_reflection (linear HDR), w = unused
    pub gnd_col: [f32; 4],
    /// xyz = bidirect coefficient, w = unused
    pub bidirect_col: [f32; 4],
    /// xy = size, zw = mask_size
    pub size_mask: [f32; 4],
    pub detail_rect: [f32; 4],
    pub brush: [f32; 4],
    pub brush_color: [f32; 4],
    pub grid: [f32; 4],
    /// x = height_min, y = height_max, z = sea, w = tide
    pub height_sea: [f32; 4],
    /// x = waves, y = time, z = exposure, w = unused
    pub params0: [f32; 4],
    /// x = surface_range, y = full_detail_dist, z = parallax, w = blend_sharp
    pub params1: [f32; 4],
    /// x = tile, y = sat_norm_start, z = sat_norm_end, w = terrain_norm_power
    pub params2: [f32; 4],
    /// x = wet_floor, y = vol_fog_offset, z = fog_sea, w = unused
    pub params3: [f32; 4],
    /// x = mode, y = ortho, z = has_sat, w = has_sea
    pub flags0: [i32; 4],
    /// x = has_shadow, y = height_blend, z = bicubic, w = game
    pub flags1: [i32; 4],
    /// x = pixels, y = brush_shape, z = has_holes, w = has_flow
    pub flags2: [i32; 4],
    /// x = has_density, y = has_loot (2 for a coloured picture), z = has_mid_detail, w = has_terrain_normal
    pub flags3: [i32; 4],
    /// 20 LOD range floats packed into 5 vec4s.
    pub range: [[f32; 4]; 5],
    /// xyz = colour far things fade into (linear HDR), w = 1 if game sky
    pub fog_color: [f32; 4],
    /// xyz = colour far things fade into toward sun (linear HDR), w = godray_strength
    pub fog_sun_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct TerrainShadowUniforms {
    pub vp: [f32; 16],
    /// xyz = eye, w = cell
    pub eye_cell: [f32; 4],
    /// xy = size, zw = unused
    pub size_pad: [f32; 4],
    pub range: [[f32; 4]; 5],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct OutsideUniforms {
    pub vp: [f32; 16],
    /// xyz = cam, w = cell
    pub cam_cell: [f32; 4],
    /// xyz = eye, w = world
    pub eye_world: [f32; 4],
    /// xyz = sun, w = fog
    pub sun_fog: [f32; 4],
    /// xyz = sun_col (linear HDR), w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb (linear HDR), w = haze_fog
    pub amb_haze: [f32; 4],
    /// xyz = ground_reflection (linear HDR), w = unused
    pub gnd_col: [f32; 4],
    /// xyz = bidirect coefficient, w = unused
    pub bidirect_col: [f32; 4],
    /// xy = size, z = vol_fog_offset, w = fog_sea
    pub size_fog: [f32; 4],
    /// x = exposure, y = tile, z = surface_range, w = full_detail_dist
    pub params0: [f32; 4],
    /// x = sea, y = tide, z = waves, w = time
    pub params1: [f32; 4],
    /// x = wet_floor, y = outside_synth, z = has_sea, w = ortho
    pub params2: [f32; 4],
    /// x = mode, y = has_outside_sat, z = has_outside_tex, w = has_outside_nopx
    pub flags: [i32; 4],
    /// xyz = colour far things fade into (linear HDR)
    pub fog_color: [f32; 4],
    /// xyz = sun-direction haze colour (linear HDR)
    pub fog_sun_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct WaterUniforms {
    pub vp: [f32; 16],
    /// xyz = cam, w = cell
    pub cam_cell: [f32; 4],
    /// xyz = eye, w = sea
    pub eye_sea: [f32; 4],
    /// xyz = sun, w = fog
    pub sun_fog: [f32; 4],
    /// xyz = sun_col (linear HDR), w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb (linear HDR), w = haze_fog
    pub amb_haze: [f32; 4],
    /// xyz = water_deep, w = vol_fog_offset
    pub water_deep_fog: [f32; 4],
    /// xyz = foam_color, w = fog_sea
    pub foam_col_fog: [f32; 4],
    /// xyz = water_color, w = exposure
    pub water_col_exp: [f32; 4],
    /// xy = size, z = tide, w = waves
    pub size_tide_waves: [f32; 4],
    /// x = time, y = area.z (sea_reach), z = wave_amp, w = wave_freq
    pub wave0: [f32; 4],
    /// x = wave_persist, y = water_sun_pow, z = water_sun_inf, w = water_grey
    pub wave1: [f32; 4],
    /// x = water_extinct, y = foam_power, z = water_norm_pow, w = overcast
    pub wave2: [f32; 4],
    /// x = wave_octaves, y = ortho, z = 0, w = 0
    pub flags: [i32; 4],
    /// xyz = colour far things fade into (linear HDR)
    pub fog_color: [f32; 4],
    /// xyz = sun-direction haze colour (linear HDR)
    pub fog_sun_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MeshFrameUniforms {
    pub vp: [f32; 16],
    pub inv_vp: [f32; 16],
    pub lights: [[f32; 16]; 3],
    /// xyz = cascade split distances (m), w = unused
    pub csm_splits: [f32; 4],
    /// xyz = per-cascade depth biases, w = unused
    pub csm_biases: [f32; 4],
    /// xyz = cam, w = cell
    pub cam_cell: [f32; 4],
    /// xyz = eye, w = exposure
    pub eye_exp: [f32; 4],
    /// xyz = sun, w = fog
    pub sun_fog: [f32; 4],
    /// xyz = sun_col (linear HDR), w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb (linear HDR), w = haze_fog
    pub amb_haze: [f32; 4],
    /// xyz = ground_reflection (linear HDR), w = target_width
    pub gnd_vw: [f32; 4],
    /// xyz = bidirect coefficient, w = target_height
    pub bidirect_vh: [f32; 4],
    /// xyz = water_deep, w = vol_fog_offset
    pub water_deep_fog: [f32; 4],
    /// xyz = foam_color, w = fog_sea
    pub foam_col_fog: [f32; 4],
    /// xy = size, z = time, w = unused
    pub size_time_bias: [f32; 4],
    /// x = wave_amp, y = wave_freq, z = wave_persist, w = water_sun_pow
    pub wave0: [f32; 4],
    /// x = water_sun_inf, y = water_grey, z = overcast, w = 0
    pub wave1: [f32; 4],
    /// x = ortho, y = has_shadow, z = has_env, w = wave_octaves
    pub flags: [i32; 4],
    /// xyz = colour far things fade into (linear HDR)
    pub fog_color: [f32; 4],
    /// xyz = sun-direction haze colour (linear HDR)
    pub fog_sun_color: [f32; 4],
}

/// Per-draw dynamic uniform block (256-byte aligned for WGPU dynamic uniform offsets).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MeshDrawUniforms {
    /// rgb = pond body tint, a = clarity
    pub pond_body: [f32; 4],
    /// x = wave strength, y = overlay texture blend, z = alpha, w = clip_y
    pub pond_fx_alpha_clip: [f32; 4],
    /// x = decal_lift, y = conform (0/1/2), z = decal (0/1), w = override_untextured (0/1)
    pub flags: [f32; 4],
    pub _pad: [f32; 52],
}

const _: () = assert!(std::mem::size_of::<MeshDrawUniforms>() == 256);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MatUniforms {
    pub xf: [[f32; 4]; 15],
    pub xo: [[f32; 4]; 15],
    pub mc: [[f32; 4]; 5],
    pub inv: [[f32; 4]; 15],
    pub swizzle: [[u32; 4]; 15],
    /// xyz = top, w = f0
    pub top_f0: [f32; 4],
    /// x = power, y = cut, z = unused, w = unused
    pub power_cut: [f32; 4],
    /// x = mode, y = textured, z = one_sided, w = unused
    pub mode_tex: [i32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ImpostorUniforms {
    pub vp: [f32; 16],
    /// xyz = cam, w = fog
    pub cam_fog: [f32; 4],
    /// xyz = right, w = haze_dist
    pub right_haze: [f32; 4],
    /// xyz = eye, w = haze_fog
    pub eye_haze: [f32; 4],
    /// xyz = sun_col (linear HDR), w = vol_fog_offset
    pub sun_col_vol: [f32; 4],
    /// xyz = amb (linear HDR), w = fog_sea
    pub amb_sea: [f32; 4],
    /// xyz = ground_reflection (linear HDR), w = exposure
    pub gnd_exp: [f32; 4],
    /// xyz = sun direction, w = unused
    pub sun_dir: [f32; 4],
    /// xyz = colour far things fade into (linear HDR)
    pub fog_color: [f32; 4],
    /// xyz = sun-direction haze colour (linear HDR)
    pub fog_sun_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct SkyUniforms {
    /// xyz = f, w = exposure
    pub f_exp: [f32; 4],
    /// xyz = r, w = time
    pub r_time: [f32; 4],
    /// xyz = u, w = stars
    pub u_stars: [f32; 4],
    /// xyz = sun, w = overcast
    pub sun_overcast: [f32; 4],
    /// xy = t, z = has_atmo, w = has_env
    pub t_flags: [f32; 4],
    /// x = the game's sky is on, y = blend of the two stages, zw = turn of the high and low clouds
    pub game: [f32; 4],
    /// xyz = light of the clouds, w = sun through the clouds
    pub light_sky: [f32; 4],
    /// xyz = light around the sun
    pub light_sun: [f32; 4],
    /// xyz = light of the haze
    pub light_haze: [f32; 4],
    /// Which stored channel holds R, G, B, A of each picture, and 1 where it is inverted.
    pub order: [[u32; 4]; 7],
    pub inverted: [[f32; 4]; 7],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct AoUniforms {
    pub inv: [f32; 16],
    pub proj: [f32; 16],
    /// xy = texel, z = samples, w = unused
    pub texel_ao: [f32; 4],
    /// See `ao_look`.
    pub look: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct BloomUniforms {
    /// xy = src texel size, z = threshold, w = steepness
    pub texel_thresh: [f32; 4],
    /// x = filter_radius, yzw = unused
    pub params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct GodRaysUniforms {
    /// xy = sun screen UV, z = intensity, w = overburn_intensity
    pub sun_screen: [f32; 4],
    /// xyz = sun shaft tint (linear HDR), w = aspect
    pub sun_color_aspect: [f32; 4],
    /// x = overburn_start, y = overburn_end, z = active (0/1), w = unused
    pub overburn: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ExposureUniforms {
    /// x = desired_luminance, y = ev_min, z = ev_max, w = dt
    pub params: [f32; 4],
    /// x = auto_enabled (0/1), y = speed_up, z = speed_down, w = reset (1 on first frame)
    pub params2: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct PostUniforms {
    /// xy = color texel, zw = occlusion texel
    pub texels: [f32; 4],
    /// x = ao (0/1), y = fxaa (0/1), z = bloom_intensity (0 when off), w = godrays_on (0/1)
    pub params: [f32; 4],
    /// x = manual exposure, y = filmic (0/1), z = auto_exp (0/1), w = lit_mode (0/1)
    pub tone_params: [f32; 4],
    /// Filmic A (shoulder), B (linear_strength), C (linear_angle), D (toe_strength)
    pub filmic_abcd: [f32; 4],
    /// Filmic E (toe_num), F (toe_den), exposure_bias, white_point
    pub filmic_efbw: [f32; 4],
}

const FOG_WGSL: &str = r#"
fn fogFactor(wp: vec3<f32>, dist: f32, u_fog: f32, u_haze_dist: f32, u_haze_fog: f32, u_vol_fog_offset: f32, u_fog_sea: f32) -> f32 {
    let eff = u_fog * max(u_haze_fog, 0.0) + max(u_haze_dist, 0.0) * 0.00012;
    let base = 1.0 - exp(-dist * eff);
    if (u_vol_fog_offset != 0.0) {
        let h = max((u_fog_sea + u_vol_fog_offset) - wp.y, 0.0);
        let vol = 1.0 - exp(-dist * max(eff, 0.00025) * 2.2 * clamp(h / 120.0, 0.0, 1.0));
        return clamp(max(base, vol), 0.0, 1.0);
    }
    return clamp(base, 0.0, 1.0);
}

fn fogColorDir(wp: vec3<f32>, eye: vec3<f32>, sun: vec3<f32>, fog_col: vec3<f32>, fog_sun_col: vec3<f32>) -> vec3<f32> {
    let vdir = normalize(wp - eye);
    let sun_dot = max(dot(vdir, sun), 0.0);
    let low = 1.0 - smoothstep(0.05, 0.55, sun.y);
    let scatter = pow(sun_dot, 5.0) * mix(0.25, 0.68, low) * step(-0.05, sun.y);
    return mix(fog_col, fog_sun_col, scatter);
}
"#;

/// Exact terrain height matching the patch triangulation (`[a, c, b, b, c, d]`, diagonal `fx + fz = 1`)
/// and CPU `Heightmap::sample`.
const HEIGHT_WGSL: &str = r#"
fn sampleHeightTexel(tex: texture_2d<f32>, t: vec2<f32>, size: vec2<f32>) -> f32 {
    let max_c = vec2<i32>(size) - vec2<i32>(1, 1);
    let tc = clamp(t, vec2<f32>(0.0), size - vec2<f32>(1.0));
    let i0 = vec2<i32>(floor(tc));
    let i1 = min(i0 + vec2<i32>(1, 1), max_c);
    let f = tc - vec2<f32>(i0);
    let h00 = textureLoad(tex, i0, 0).r;
    let h10 = textureLoad(tex, vec2<i32>(i1.x, i0.y), 0).r;
    let h01 = textureLoad(tex, vec2<i32>(i0.x, i1.y), 0).r;
    let h11 = textureLoad(tex, i1, 0).r;
    if (f.x + f.y <= 1.0) {
        return h00 + (h10 - h00) * f.x + (h01 - h00) * f.y;
    }
    return h11 + (h01 - h11) * (1.0 - f.x) + (h10 - h11) * (1.0 - f.y);
}
"#;

const CSM_SHADOW_WGSL: &str = r#"
fn sampleCsmLayer(
    wp: vec3<f32>, n: vec3<f32>, normal_off: f32,
    light_m: mat4x4<f32>, bias: f32, ci: i32,
    sm: texture_depth_2d_array, s_cmp: sampler_comparison,
) -> vec2<f32> {
    let lq = light_m * vec4<f32>(wp + n * normal_off, 1.0);
    let p_xy = vec2<f32>(lq.x * 0.5 + 0.5, 0.5 - lq.y * 0.5);
    let p_z = lq.z;
    let edge = min(p_xy, 1.0 - p_xy);
    let inside = min(edge.x, edge.y);
    if (inside <= 0.0 || p_z <= 0.0 || p_z >= 1.0) {
        return vec2<f32>(1.0, 0.0);
    }
    let dims = vec2<f32>(textureDimensions(sm));
    let t_step = 1.0 / max(dims.x, 1.0);
    var s_sum = 0.0;
    for (var i = 0; i < 4; i = i + 1) {
        let o = vec2<f32>(f32((i & 1) * 2 - 1), f32((i & 2) - 1)) * t_step;
        s_sum += textureSampleCompareLevel(sm, s_cmp, p_xy + o, ci, p_z - bias);
    }
    return vec2<f32>(s_sum * 0.25, smoothstep(0.0, 0.08, inside));
}

fn sampleCsm(
    wp: vec3<f32>, n: vec3<f32>, dist: f32, normal_off: f32,
    lights: array<mat4x4<f32>, 3>, splits: vec4<f32>, biases: vec4<f32>,
    sm: texture_depth_2d_array, s_cmp: sampler_comparison,
) -> f32 {
    if (dist < splits.x) {
        let s0 = sampleCsmLayer(wp, n, normal_off, lights[0], biases.x, 0, sm, s_cmp);
        if (s0.y >= 0.999) { return s0.x; }
        let s1 = sampleCsmLayer(wp, n, normal_off, lights[1], biases.y, 1, sm, s_cmp);
        return mix(mix(1.0, s1.x, s1.y), s0.x, s0.y);
    }
    if (dist < splits.y) {
        let s1 = sampleCsmLayer(wp, n, normal_off, lights[1], biases.y, 1, sm, s_cmp);
        if (s1.y >= 0.999) { return s1.x; }
        let s2 = sampleCsmLayer(wp, n, normal_off, lights[2], biases.z, 2, sm, s_cmp);
        return mix(mix(1.0, s2.x, s2.y), s1.x, s1.y);
    }
    let s2 = sampleCsmLayer(wp, n, normal_off, lights[2], biases.z, 2, sm, s_cmp);
    return mix(1.0, s2.x, s2.y);
}
"#;

const WATER_WGSL: &str = r#"
fn environment(d: vec3<f32>, sun_y: f32, has_env: i32, env_tex: texture_2d<f32>, s_env: sampler, fog_color: vec3<f32>) -> vec3<f32> {
    let day = smoothstep(-0.12, 0.3, sun_y);
    let euv = vec2<f32>(atan2(d.x, d.z) / 6.2831853 + 0.5, 0.5 - asin(clamp(d.y, -1.0, 1.0)) / 3.14159265);
    let sampled_env = pow(max(textureSampleLevel(env_tex, s_env, euv, 0.0).rgb, vec3<f32>(0.0)), vec3<f32>(2.2)) * mix(0.08, 0.85, day);
    if (has_env != 0) {
        return sampled_env;
    }
    if (d.y < 0.0) {
        return mix(vec3<f32>(0.005, 0.008, 0.01), vec3<f32>(0.05, 0.06, 0.04), day);
    }
    let sky = fog_color * mix(vec3<f32>(1.0), vec3<f32>(0.45, 0.62, 0.88), pow(d.y, 0.55));
    return mix(vec3<f32>(0.015, 0.02, 0.04), sky, day);
}

fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash12(i), hash12(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash12(i + vec2<f32>(0.0, 1.0)), hash12(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y
    );
}

fn waveSlope(
    p: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, strength: f32, wave_amp: f32, wave_freq: f32, wave_octaves: i32, wave_persist: f32,
    time: f32, ripples: texture_2d<f32>, s_ripples: sampler,
) -> vec2<f32> {
    var g = vec2<f32>(0.0);
    var sum = 0.0;
    var a = 1.0;
    var tile = 113.0 * 9.0 / max(wave_freq, 0.5);
    let persist = clamp(wave_persist, 0.05, 1.5);
    for (var i = 0; i < clamp(wave_octaves, 1, 4); i = i + 1) {
        let turn = (f32(i) - 1.5) * 0.23;
        let c = cos(turn);
        let s = sin(turn);
        let m = mat2x2<f32>(c, -s, s, c);
        let drift = vec2<f32>(select(-0.35, 0.35, (i & 1) == 0), 1.0) * time * sqrt(tile) * 0.16;
        let k = 0.45 / tile;
        let n = textureSampleGrad(ripples, s_ripples, (m * p + drift) / tile + f32(i) * 0.37, m * dx * k, m * dy * k).rg * 2.0 - 0.996;
        g += (n * m) * a;
        sum += a * a;
        a *= persist;
        tile *= 0.3125;
    }
    return g / sqrt(sum) * strength * clamp(wave_amp / 0.081, 0.0, 4.0) * 0.6;
}

fn bottomLight(p: vec2<f32>, time: f32) -> f32 {
    let q = p * 1.05 + 0.35 * vec2<f32>(sin(p.y * 1.3 + time * 0.8), sin(p.x * 1.1 - time * 0.7));
    let a = abs(vnoise(q + vec2<f32>(time * 0.12, 0.0)) * 2.0 - 1.0);
    let b = abs(vnoise(vec2<f32>(q.y, -q.x) * 1.27 - vec2<f32>(0.0, time * 0.1) + 31.7) * 2.0 - 1.0);
    return max(1.0 - smoothstep(0.0, 0.2, a), 1.0 - smoothstep(0.0, 0.2, b));
}

// Linear HDR water shading (feeds directly into the Rgba16Float HDR buffer and Filmic tonemapper).
fn shadeWater(
    wp: vec3<f32>, depth: f32, foam: f32, clear: f32, body: vec3<f32>, strength: f32, extra: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>,
    eye: vec3<f32>, ortho: bool, sun: vec3<f32>, sun_col: vec3<f32>, time: f32,
    fog: f32, haze_dist: f32, haze_fog: f32, vol_fog_offset: f32, fog_sea: f32,
    wave_amp: f32, wave_freq: f32, wave_octaves: i32, wave_persist: f32,
    foam_color: vec3<f32>, water_sun_pow: f32, water_sun_inf: f32, water_grey: f32, overcast: f32,
    ripples: texture_2d<f32>, s_ripples: sampler, fog_color: vec4<f32>, fog_sun_color: vec4<f32>,
) -> vec4<f32> {
    let dist = select(distance(wp, eye), 0.0, ortho);
    let V = select(normalize(eye - wp), vec3<f32>(0.0, 1.0, 0.0), ortho);
    let g = waveSlope(wp.xz, dx, dy, strength, wave_amp, wave_freq, wave_octaves, wave_persist, time, ripples, s_ripples);
    let N = normalize(vec3<f32>(-g.x * 0.37 - extra.x, 1.0, -g.y * 0.37 - extra.y));
    let Ns = normalize(vec3<f32>(-g.x * 1.3 - extra.x, 1.0, -g.y * 1.3 - extra.y));
    let nv = clamp(dot(N, V), 0.0, 1.0);
    let f = 0.02 + 0.9 * pow(1.0 - nv, 3.0);
    let horizon = fog_color.xyz * select(mix(0.12, 1.0, smoothstep(-0.12, 0.3, sun.y)), 1.0, fog_color.w > 0.5);
    let dull = overcast * overcast;
    let above = horizon * mix(vec3<f32>(0.55, 0.72, 0.96), vec3<f32>(0.85), dull);
    let r = reflect(-V, N);
    let refl = mix(horizon, above, pow(clamp(abs(r.y), 0.0, 1.0), 0.55));
    let body_lin = pow(max(body, vec3<f32>(0.0)), vec3<f32>(2.2));
    var deep = horizon * (vec3<f32>(0.12, 0.14, 0.18) + body_lin * 2.2) * (1.0 + 0.35 * dull);
    deep = mix(vec3<f32>(dot(deep, vec3<f32>(0.2126, 0.7152, 0.0722))), deep, clamp(water_grey, 0.0, 1.0) * (1.0 - 0.65 * dull));
    let path = max(depth, 0.0) * (1.0 + 1.0 / max(V.y, 0.1));
    let T = exp(-path * 2.5 / max(clear, 0.1));
    let H = normalize(V + sun);
    let glint = pow(max(dot(Ns, H), 0.0), max(water_sun_pow, 4.0)) * water_sun_inf * (1.0 - 0.5 * dull) * step(0.0, sun.y) * select(1.0, 0.0, ortho);
    // HDR specular glint so sunlit water naturally catches DayZ Bloom!
    let spec = sun_col * min(glint * 0.45, 3.5);
    var c = deep * (1.0 - T) * (1.0 - f) + refl * f + spec;
    var a = max(1.0 - T * (1.0 - f), clamp(glint, 0.0, 1.0));
    if (T > 0.05 && strength > 0.0 && sun.y > 0.0 && !ortho) {
        let below = wp.xz - V.xz / max(V.y, 0.2) * depth * 0.75;
        let fade = (1.0 - smoothstep(25.0, 70.0, dist)) * smoothstep(0.05, 0.4, depth) * T * (1.0 - f) * (1.0 - dull);
        let net = bottomLight(below, time) * fade * 0.18;
        c += horizon * net;
        a = max(a, net);
    }
    let fc = pow(clamp(foam_color * 3.2, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2)) * horizon * 1.4;
    c = mix(c, fc, foam);
    a = mix(a, 1.0, foam);
    let k = max(fogFactor(wp, dist, fog, haze_dist, haze_fog, vol_fog_offset, fog_sea), 1.0 - exp(-dist / 1300.0));
    let fcol = fogColorDir(wp, eye, sun, horizon, fog_sun_color.xyz);
    c = mix(c, fcol * max(a, 1e-3), k);
    a = mix(a, 1.0, k);
    return vec4<f32>(c / max(a, 1e-3), clamp(a, 0.0, 1.0));
}
"#;

const SEA_WGSL: &str = r#"
fn surge(p: vec2<f32>, time: f32) -> f32 {
    return sin(time * 0.70 - dot(p, vec2<f32>(0.0314, 0.0236))) * 0.75
         + sin(time * 0.43 + dot(p, vec2<f32>(-0.011, 0.017)) + 1.3) * 0.25;
}
fn seaLevel(p: vec2<f32>, sea: f32, tide: f32, waves: f32, time: f32) -> f32 {
    return sea + tide + waves * surge(p, time);
}
"#;

const TERRAIN_HEADER_WGSL: &str = r#"
struct TerrainUniforms {
    vp: mat4x4<f32>,
    lights: array<mat4x4<f32>, 3>,
    csm_splits: vec4<f32>,
    csm_biases: vec4<f32>,
    cam_cell: vec4<f32>,
    eye_world: vec4<f32>,
    sun_fog: vec4<f32>,
    sun_col_haze: vec4<f32>,
    amb_haze: vec4<f32>,
    gnd_col: vec4<f32>,
    bidirect_col: vec4<f32>,
    size_mask: vec4<f32>,
    detail_rect: vec4<f32>,
    brush: vec4<f32>,
    brush_color: vec4<f32>,
    grid: vec4<f32>,
    height_sea: vec4<f32>,
    params0: vec4<f32>,
    params1: vec4<f32>,
    params2: vec4<f32>,
    params3: vec4<f32>,
    flags0: vec4<i32>,
    flags1: vec4<i32>,
    flags2: vec4<i32>,
    flags3: vec4<i32>,
    range: array<vec4<f32>, 5>,
    fog_color: vec4<f32>,
    fog_sun_color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: TerrainUniforms;
@group(0) @binding(1) var s_linear_clamp: sampler;
@group(0) @binding(2) var s_linear_repeat: sampler;
@group(0) @binding(3) var s_nearest_clamp: sampler;
@group(0) @binding(4) var s_shadow: sampler_comparison;

@group(1) @binding(0) var u_height: texture_2d<f32>;
@group(1) @binding(1) var u_mask: texture_2d<u32>;
@group(1) @binding(2) var u_holes: texture_2d<u32>;
@group(1) @binding(3) var u_sat: texture_2d<f32>;
@group(1) @binding(4) var u_detail: texture_2d<f32>;
@group(1) @binding(5) var u_palette: texture_2d<f32>;
@group(1) @binding(6) var u_layers: texture_2d_array<f32>;
@group(1) @binding(7) var u_layer_normals: texture_2d_array<f32>;
@group(1) @binding(8) var u_shadow: texture_depth_2d_array;
@group(1) @binding(9) var u_flow: texture_2d<f32>;
@group(1) @binding(10) var u_density: texture_2d<f32>;
@group(1) @binding(11) var u_loot: texture_2d<f32>;
@group(1) @binding(12) var u_mid_detail: texture_2d<f32>;
@group(1) @binding(13) var u_terrain_normal: texture_2d<f32>;
"#;

pub(super) fn terrain_shadow_wgsl() -> String {
    format!(
        "{HEIGHT_WGSL}\n{}",
        r#"
struct TerrainShadowUniforms {
    vp: mat4x4<f32>,
    eye_cell: vec4<f32>,
    size_pad: vec4<f32>,
    range: array<vec4<f32>, 5>,
};

@group(0) @binding(0) var<uniform> u: TerrainShadowUniforms;
@group(1) @binding(0) var u_height: texture_2d<f32>;

struct VsIn {
    @location(0) a_grid: vec2<f32>,
    @location(1) i_patch: vec4<f32>,
};

fn getRange(idx: u32) -> f32 {
    return u.range[idx >> 2u][idx & 3u];
}

@vertex
fn vs_main(in: VsIn) -> @builtin(position) vec4<f32> {
    let size = u.size_pad.xy;
    let cell = u.eye_cell.w;
    let t = in.i_patch.xy + in.a_grid * in.i_patch.z;
    let y0 = sampleHeightTexel(u_height, min(t, size - vec2<f32>(1.0)), size);
    let d = distance(vec3<f32>(t.x * cell, y0, t.y * cell), u.eye_cell.xyz);
    let r = getRange(u32(clamp(in.i_patch.w, 0.0, 19.0)));
    let morph = clamp((d - r * 0.72) / (r * 0.28), 0.0, 1.0);
    let g = in.a_grid - fract(in.a_grid * 0.5) * 2.0 * morph;
    let m = in.i_patch.xy + g * in.i_patch.z;
    let y = sampleHeightTexel(u_height, min(m, size - vec2<f32>(1.0)), size);
    let world = vec3<f32>(m.x * cell, y, m.y * cell);
    return u.vp * vec4<f32>(world, 1.0);
}
"#
    )
}

pub(super) fn terrain_wgsl() -> String {
    format!(
        "{TERRAIN_HEADER_WGSL}\n{HEIGHT_WGSL}\n{FOG_WGSL}\n{CSM_SHADOW_WGSL}\n{SEA_WGSL}\n{}",
        r#"
struct VsIn {
    @location(0) a_grid: vec2<f32>,
    @location(1) i_patch: vec4<f32>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) v_world: vec3<f32>,
};

fn getRange(idx: u32) -> f32 {
    return u.range[idx >> 2u][idx & 3u];
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let size = u.size_mask.xy;
    let cell = u.cam_cell.w;
    let t = in.i_patch.xy + in.a_grid * in.i_patch.z;
    let y0 = sampleHeightTexel(u_height, min(t, size - vec2<f32>(1.0)), size);
    let d = distance(vec3<f32>(t.x * cell, y0, t.y * cell), u.eye_world.xyz);
    let r = getRange(u32(clamp(in.i_patch.w, 0.0, 19.0)));
    let morph = clamp((d - r * 0.72) / (r * 0.28), 0.0, 1.0);
    let g = in.a_grid - fract(in.a_grid * 0.5) * 2.0 * morph;
    let m = in.i_patch.xy + g * in.i_patch.z;
    let y = sampleHeightTexel(u_height, min(m, size - vec2<f32>(1.0)), size);
    let world = vec3<f32>(m.x * cell, y, m.y * cell);
    var out: VsOut;
    out.v_world = world;
    out.pos = u.vp * vec4<f32>(world - u.cam_cell.xyz, 1.0);
    return out;
}

fn lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn H(p: vec2<f32>) -> f32 {
    return sampleHeightTexel(u_height, p / u.cam_cell.w, u.size_mask.xy);
}

fn normalAt(p: vec2<f32>) -> vec3<f32> {
    let d = u.cam_cell.w;
    let x = H(p + vec2<f32>(d, 0.0)) - H(p - vec2<f32>(d, 0.0));
    let z = H(p + vec2<f32>(0.0, d)) - H(p - vec2<f32>(0.0, d));
    return normalize(vec3<f32>(-x, 2.0 * d, -z));
}

fn maskAt(p: vec2<i32>) -> u32 {
    let ms = vec2<i32>(u.size_mask.zw) - vec2<i32>(1, 1);
    return textureLoad(u_mask, clamp(p, vec2<i32>(0, 0), ms), 0).r;
}

fn pal(i: u32) -> vec3<f32> {
    return textureLoad(u_palette, vec2<i32>(i32(min(i, 255u)), 0), 0).rgb;
}

fn avg(i: u32) -> vec3<f32> {
    return textureLoad(u_palette, vec2<i32>(i32(min(i, 255u)), 1), 0).rgb;
}

fn heightBlend(h: vec4<f32>, w: vec4<f32>, sharp: f32) -> vec4<f32> {
    let b = w * 1.6 + h - step(w, vec4<f32>(0.0)) * 3.0;
    let m = max(max(b.x, b.y), max(b.z, b.w)) - mix(0.45, 0.06, sharp);
    let r = max(b - m, vec4<f32>(0.0));
    return r / max(r.x + r.y + r.z + r.w, 1e-4);
}

fn thash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn tnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u2 = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(thash(i), thash(i + vec2<f32>(1.0, 0.0)), u2.x),
        mix(thash(i + vec2<f32>(0.0, 1.0)), thash(i + vec2<f32>(1.0, 1.0)), u2.x),
        u2.y
    );
}

fn bspline(t: f32) -> vec4<f32> {
    let s = 1.0 - t;
    return vec4<f32>(
        s * s * s,
        4.0 - 6.0 * t * t + 3.0 * t * t * t,
        1.0 + 3.0 * t + 3.0 * t * t - 3.0 * t * t * t,
        t * t * t
    ) / 6.0;
}

struct SurfBlend {
    ids: vec4<u32>,
    share: vec4<f32>,
};

fn surfacesAt(mp: vec2<f32>, bicubic: i32) -> SurfBlend {
    let base = vec2<i32>(floor(mp)) - vec2<i32>(1, 1);
    let f = mp - floor(mp);
    var ids = vec4<u32>(maskAt(base + vec2<i32>(1, 1)));
    var share = vec4<f32>(0.0);
    var n = 1;
    if (bicubic == 0) {
        let wx = array<f32, 2>(1.0 - f.x, f.x);
        let wy = array<f32, 2>(1.0 - f.y, f.y);
        for (var j = 0; j < 2; j = j + 1) {
            for (var i = 0; i < 2; i = i + 1) {
                let l = maskAt(base + vec2<i32>(i + 1, j + 1));
                let w = wx[i] * wy[j];
                if (l == ids.x) { share.x += w; }
                else if (n > 1 && l == ids.y) { share.y += w; }
                else if (n > 2 && l == ids.z) { share.z += w; }
                else if (n > 3 && l == ids.w) { share.w += w; }
                else if (n == 1) { ids.y = l; share.y = w; n = 2; }
                else if (n == 2) { ids.z = l; share.z = w; n = 3; }
                else if (n == 3) { ids.w = l; share.w = w; n = 4; }
            }
        }
    } else {
        let wx = bspline(f.x);
        let wy = bspline(f.y);
        for (var j = 0; j < 4; j = j + 1) {
            for (var i = 0; i < 4; i = i + 1) {
                let l = maskAt(base + vec2<i32>(i, j));
                let w = wx[i] * wy[j];
                if (l == ids.x) { share.x += w; }
                else if (n > 1 && l == ids.y) { share.y += w; }
                else if (n > 2 && l == ids.z) { share.z += w; }
                else if (n > 3 && l == ids.w) { share.w += w; }
                else if (n == 1) { ids.y = l; share.y = w; n = 2; }
                else if (n == 2) { ids.z = l; share.z = w; n = 3; }
                else if (n == 3) { ids.w = l; share.w = w; n = 4; }
            }
        }
    }
    share /= max(share.x + share.y + share.z + share.w, 1e-4);
    var res: SurfBlend;
    res.ids = ids;
    res.share = share;
    return res;
}

fn ramp(t_in: f32) -> vec3<f32> {
    let t = clamp(t_in, 0.0, 1.0);
    let a = vec3<f32>(0.13, 0.34, 0.20);
    let b = vec3<f32>(0.55, 0.62, 0.30);
    let c = vec3<f32>(0.56, 0.42, 0.28);
    let d = vec3<f32>(0.95, 0.95, 0.97);
    if (t < 0.33) { return mix(a, b, t / 0.33); }
    if (t < 0.66) { return mix(b, c, (t - 0.33) / 0.33); }
    return mix(c, d, (t - 0.66) / 0.34);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let v_world = in.v_world;
    let cell = u.cam_cell.w;
    let world_m = u.eye_world.w;
    let eye = u.eye_world.xyz;
    let sun = u.sun_fog.xyz;
    let fog_val = u.sun_fog.w;
    let sun_col = u.sun_col_haze.xyz;
    let haze_dist = u.sun_col_haze.w;
    let amb = u.amb_haze.xyz;
    let haze_fog = u.amb_haze.w;
    let gnd = u.gnd_col.xyz;
    let bidir = u.bidirect_col.xyz;
    let mask_size = u.size_mask.zw;
    let height_range = u.height_sea.xy;
    let sea = u.height_sea.z;
    let tide = u.height_sea.w;
    let waves = u.params0.x;
    let time = u.params0.y;
    let surface_range = u.params1.x;
    let full_detail_dist = u.params1.y;
    let parallax = u.params1.z;
    let blend_sharp = u.params1.w;
    let tile = u.params2.x;
    let sat_norm_start = u.params2.y;
    let sat_norm_end = u.params2.z;
    let terrain_norm_power = u.params2.w;
    let wet_floor = u.params3.x;
    let vol_fog_offset = u.params3.y;
    let fog_sea = u.params3.z;
    let mode = u.flags0.x;
    let ortho = u.flags0.y;
    let has_sat = u.flags0.z;
    let has_sea = u.flags0.w;
    let has_shadow = u.flags1.x;
    let height_blend = u.flags1.y;
    let bicubic = u.flags1.z;
    let game = u.flags1.w;
    let pixels = u.flags2.x;
    let brush_shape = u.flags2.y;
    let has_holes = u.flags2.z;
    let has_flow = u.flags2.w;
    let has_density = u.flags3.x;
    let has_loot = u.flags3.y;
    let has_mid_detail = u.flags3.z;
    let has_terrain_normal = u.flags3.w;

    if (has_holes != 0) {
        let hc = clamp(vec2<i32>(floor(v_world.xz / cell)), vec2<i32>(0), vec2<i32>(u.size_mask.xy) - vec2<i32>(1));
        if (textureLoad(u_holes, hc, 0).r > 0u) {
            discard;
        }
    }

    let uv = vec2<f32>(v_world.x, world_m - v_world.z) / world_m;
    let n = normalAt(v_world.xz);
    let dist = distance(v_world, eye);
    let t_base = v_world.xz * tile;
    let t_dx = dpdx(t_base);
    let t_dy = dpdy(t_base);
    let uv_dx = dpdx(uv);
    let uv_dy = dpdy(uv);
    let q = (uv - u.detail_rect.xy) / u.detail_rect.zw;
    let q_dx = dpdx(q);
    let q_dy = dpdy(q);
    let grid_x_fw = fwidth(v_world.xz / max(u.grid.x, 1e-4));
    let grid_y_fw = fwidth(v_world.xz / max(u.grid.y, 1e-4));
    let grid_w_fw = fwidth(v_world.xz / max(u.grid.w, 1e-4));
    let contour_l = v_world.y / max(u.grid.z, 1e-4);
    let contour_fw = fwidth(contour_l);
    let contour_m_fw = fwidth(contour_l / 5.0);
    let bv = abs(v_world.xz - u.brush.xy);
    var bd = length(bv);
    if (brush_shape == 1) { bd = max(bv.x, bv.y); }
    else if (brush_shape == 2) { bd = bv.x + bv.y; }
    let brush_px = fwidth(bd) * 1.5;

    let mp = uv * mask_size - 0.5;
    var sb = surfacesAt(mp, bicubic);
    var ids = sb.ids;
    var sh = sb.share;
    if (pixels != 0) {
        ids = vec4<u32>(maskAt(vec2<i32>(floor(mp + 0.5))));
        sh = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    }
    let a = ids.x;
    let b = ids.y;
    let c = ids.z;
    let d = ids.w;
    if (game == 0) {
        let edge = clamp(sh * (1.0 - sh) * 4.0, vec4<f32>(0.0), vec4<f32>(1.0));
        if (max(max(edge.x, edge.y), max(edge.z, edge.w)) > 0.001) {
            let gp = v_world.xz;
            let wobble = vec4<f32>(tnoise(gp * 0.21), tnoise(gp * 0.21 + 37.0), tnoise(gp * 0.21 + 71.0), tnoise(gp * 0.21 + 113.0)) * 0.5
                       + vec4<f32>(tnoise(gp * 0.9), tnoise(gp * 0.9 + 19.0), tnoise(gp * 0.9 + 53.0), tnoise(gp * 0.9 + 97.0)) * 0.3
                       + vec4<f32>(tnoise(gp * 2.6), tnoise(gp * 2.6 + 7.0), tnoise(gp * 2.6 + 29.0), tnoise(gp * 2.6 + 61.0)) * 0.2 - 0.5;
            sh = max(sh + wobble * edge * 1.5 * step(vec4<f32>(0.0001), sh), vec4<f32>(0.0));
            sh /= max(sh.x + sh.y + sh.z + sh.w, 1e-4);
        }
    }
    var wa = sh.x;
    var wb = sh.y;
    var wc = sh.z;
    var wd = sh.w;
    let palette = pal(a) * wa + pal(b) * wb + pal(c) * wc + pal(d) * wd;

    var sat = palette;
    if (has_sat != 0) {
        sat = textureSampleGrad(u_sat, s_linear_clamp, uv, uv_dx, uv_dy).rgb;
        let e = smoothstep(vec2<f32>(0.0), vec2<f32>(0.04), q) * smoothstep(vec2<f32>(0.0), vec2<f32>(0.04), 1.0 - q);
        let k = e.x * e.y;
        if (k > 0.0) {
            sat = mix(sat, textureSampleGrad(u_detail, s_linear_clamp, q, q_dx, q_dy).rgb, k);
        }
    }

    var shade = 1.0;
    if (has_shadow != 0 && mode == 0) {
        shade = sampleCsm(v_world, n, dist, 0.0, u.lights, u.csm_splits, u.csm_biases, u_shadow, s_shadow);
    }

    let hill_l = 0.45 + 0.55 * max(dot(n, sun), 0.0) * shade;
    var col = vec3<f32>(0.0);
    var amb_share = 0.0;

    if (mode == 0) {
        var alb = sat;
        if (has_mid_detail != 0 && ortho == 0) {
            let mid_in = smoothstep(full_detail_dist * 0.7, max(surface_range, full_detail_dist + 1.0), dist);
            let mid_out = 1.0 - smoothstep(450.0, 1600.0, dist);
            let mid_w = mid_in * mid_out * 0.65;
            if (mid_w > 0.002) {
                let mco = textureSampleLevel(u_mid_detail, s_linear_repeat, v_world.xz * 0.025, 0.0).rgb;
                alb *= mix(vec3<f32>(1.0), mco * 2.0, mid_w);
            }
        }
        var bn = n;
        var pom_shadow = 1.0;
        let s0 = select(full_detail_dist, 0.0, ortho != 0);
        let s1 = select(surface_range, surface_range * 3.7, ortho != 0);
        let near = 1.0 - smoothstep(s0, s1, dist);
        if (has_terrain_normal != 0) {
            let nw = smoothstep(sat_norm_start, max(sat_norm_end, sat_norm_start + 1.0), dist);
            let gn = textureSampleGrad(u_terrain_normal, s_linear_clamp, uv, uv_dx, uv_dy).xyz * 2.0 - 1.0;
            let strength = clamp(terrain_norm_power * 0.22, 0.0, 1.5) * nw;
            bn = normalize(bn + vec3<f32>(gn.x, 0.0, gn.y) * strength);
        }
        if (near > 0.002) {
            var t = t_base;
            let share = vec4<f32>(wa, wb, wc, wd);
            let pfade = near * (1.0 - smoothstep(12.0, 40.0, dist)) * select(1.0, 0.0, ortho != 0);
            let hb = wb > 0.001;
            let hc = wc > 0.001;
            let hd = wd > 0.001;
            var hit_h = 0.5;
            if (parallax > 0.0 && pfade > 0.01) {
                let V = normalize(eye - v_world);
                let vn = max(dot(V, n), 0.2);
                let vt = V - n * dot(V, n);
                let P = -vt.xz / vn * parallax * pfade * tile;
                let STEPS = 12;
                let stepd = 1.0 / f32(STEPS);
                var tp = t;
                var depth = 0.0;
                var hh = vec4<f32>(
                    textureSampleGrad(u_layers, s_linear_repeat, tp, i32(a), t_dx, t_dy).a,
                    select(0.0, textureSampleGrad(u_layers, s_linear_repeat, tp, i32(b), t_dx, t_dy).a, hb),
                    select(0.0, textureSampleGrad(u_layers, s_linear_repeat, tp, i32(c), t_dx, t_dy).a, hc),
                    select(0.0, textureSampleGrad(u_layers, s_linear_repeat, tp, i32(d), t_dx, t_dy).a, hd),
                );
                var hw = select(share, heightBlend(hh, share, blend_sharp), height_blend != 0);
                var surf = 1.0 - dot(hw, hh);
                var before = surf;
                for (var i = 0; i < STEPS; i = i + 1) {
                    if (depth >= surf) { break; }
                    before = surf - depth;
                    tp += P * stepd;
                    depth += stepd;
                    hh = vec4<f32>(
                        textureSampleGrad(u_layers, s_linear_repeat, tp, i32(a), t_dx, t_dy).a,
                        select(0.0, textureSampleGrad(u_layers, s_linear_repeat, tp, i32(b), t_dx, t_dy).a, hb),
                        select(0.0, textureSampleGrad(u_layers, s_linear_repeat, tp, i32(c), t_dx, t_dy).a, hc),
                        select(0.0, textureSampleGrad(u_layers, s_linear_repeat, tp, i32(d), t_dx, t_dy).a, hd),
                    );
                    hw = select(share, heightBlend(hh, share, blend_sharp), height_blend != 0);
                    surf = 1.0 - dot(hw, hh);
                }
                let after = surf - depth;
                let k = before / max(before - after, 1e-4);
                t = tp - P * stepd * (1.0 - clamp(k, 0.0, 1.0));
                hit_h = 1.0 - clamp(depth - stepd * (1.0 - clamp(k, 0.0, 1.0)), 0.0, 1.0);

                // HEIGHTSHADOW: DayZ-style parallax relief self-shadowing along the sun direction.
                let ln = dot(sun, n);
                if (ln > 0.06 && shade > 0.05) {
                    let lt = sun - n * ln;
                    let Lstep = lt.xz / max(ln, 0.25) * parallax * pfade * tile * 0.25;
                    var occ = 0.0;
                    for (var si = 1; si <= 4; si = si + 1) {
                        let stp = t + Lstep * f32(si);
                        let shh = vec4<f32>(
                            textureSampleGrad(u_layers, s_linear_repeat, stp, i32(a), t_dx, t_dy).a,
                            select(0.0, textureSampleGrad(u_layers, s_linear_repeat, stp, i32(b), t_dx, t_dy).a, hb),
                            select(0.0, textureSampleGrad(u_layers, s_linear_repeat, stp, i32(c), t_dx, t_dy).a, hc),
                            select(0.0, textureSampleGrad(u_layers, s_linear_repeat, stp, i32(d), t_dx, t_dy).a, hd),
                        );
                        let shw = select(share, heightBlend(shh, share, blend_sharp), height_blend != 0);
                        let sample_h = dot(shw, shh);
                        let ray_h = hit_h + f32(si) * 0.14;
                        occ = max(occ, (sample_h - ray_h) * (1.0 - f32(si) * 0.18));
                    }
                    pom_shadow = 1.0 - clamp(occ * 2.2, 0.0, 0.72) * pfade;
                }
            }
            let ra = textureSampleGrad(u_layers, s_linear_repeat, t, i32(a), t_dx, t_dy);
            let rb = select(vec4<f32>(0.0), textureSampleGrad(u_layers, s_linear_repeat, t, i32(b), t_dx, t_dy), hb);
            let rc = select(vec4<f32>(0.0), textureSampleGrad(u_layers, s_linear_repeat, t, i32(c), t_dx, t_dy), hc);
            let rd = select(vec4<f32>(0.0), textureSampleGrad(u_layers, s_linear_repeat, t, i32(d), t_dx, t_dy), hd);
            let ta = ra.rgb;
            let tb = rb.rgb;
            let tc = rc.rgb;
            let td = rd.rgb;
            if (height_blend != 0 && (hb || hc || hd)) {
                let lift = heightBlend(vec4<f32>(ra.a, rb.a, rc.a, rd.a), share, blend_sharp);
                wa = lift.x; wb = lift.y; wc = lift.z; wd = lift.w;
            }
            var s = ta / max(avg(a), vec3<f32>(0.05)) * wa;
            var raw = ta * wa;
            if (wb > 0.001) { s += tb / max(avg(b), vec3<f32>(0.05)) * wb; raw += tb * wb; }
            if (wc > 0.001) { s += tc / max(avg(c), vec3<f32>(0.05)) * wc; raw += tc * wc; }
            if (wd > 0.001) { s += td / max(avg(d), vec3<f32>(0.05)) * wd; raw += td * wd; }
            let tinted = sat * clamp(s, vec3<f32>(0.4), vec3<f32>(1.6));
            alb = mix(alb, mix(raw, tinted, select(0.0, 0.45, has_sat != 0)), near);
            var tn_acc = textureSampleGrad(u_layer_normals, s_linear_repeat, t, i32(a), t_dx, t_dy).xyz * wa;
            if (wb > 0.001) { tn_acc += textureSampleGrad(u_layer_normals, s_linear_repeat, t, i32(b), t_dx, t_dy).xyz * wb; }
            if (wc > 0.001) { tn_acc += textureSampleGrad(u_layer_normals, s_linear_repeat, t, i32(c), t_dx, t_dy).xyz * wc; }
            if (wd > 0.001) { tn_acc += textureSampleGrad(u_layer_normals, s_linear_repeat, t, i32(d), t_dx, t_dy).xyz * wd; }
            let tn = tn_acc * 2.0 - 1.0;
            bn = normalize(bn + vec3<f32>(tn.x, 0.0, tn.y) * near);
        }
        var wet = 0.0;
        if (has_sea != 0) {
            let lvl = seaLevel(v_world.xz, sea, tide, waves, time);
            let reach = sea + tide + waves + 0.25;
            wet = select(1.0 - smoothstep(lvl, max(reach, lvl + 0.05), v_world.y), 1.0, v_world.y < lvl);
            wet *= step(lvl - 40.0, v_world.y);
            let dark = clamp(wet_floor * 0.48, 0.0, 0.65);
            alb *= mix(1.0, select(1.0 - dark, 1.0 - dark * 1.45, v_world.y < lvl), wet);
        }
        let alb_lin = lin(alb);
        let hemi = amb * (0.52 + 0.48 * clamp(n.y, 0.0, 1.0)) + gnd * clamp(-n.y, 0.0, 1.0);
        let ndl = max(dot(bn, sun), 0.0);
        let back = max(dot(bn, -sun), 0.0);
        let amb_lit = alb_lin * hemi;
        var dir_lit = alb_lin * sun_col * (ndl * shade * pom_shadow + bidir * back * 0.18 * (0.25 + 0.75 * shade));
        // Subtle dielectric terrain specular, enhanced on wet shorelines.
        if (ortho == 0 && ndl > 0.0 && shade > 0.05) {
            let V = normalize(eye - v_world);
            let H = normalize(V + sun);
            let fres = 0.025 + 0.18 * pow(1.0 - max(dot(bn, V), 0.0), 4.0);
            let spec_pow = mix(18.0, 72.0, wet);
            let spec_str = mix(0.035, 0.38, wet);
            dir_lit += sun_col * (pow(max(dot(bn, H), 0.0), spec_pow) * spec_str * fres * shade * pom_shadow);
        }
        col = amb_lit + dir_lit;
        let al = dot(amb_lit, vec3<f32>(0.2126, 0.7152, 0.0722));
        let tl = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
        amb_share = clamp(al / max(tl, 1e-4), 0.0, 1.0);
    } else if (mode == 1) {
        col = lin(sat);
    } else if (mode == 2) {
        col = lin(pal(maskAt(vec2<i32>(floor(uv * mask_size)))));
    } else if (mode == 3) {
        col = lin(vec3<f32>(0.62) * hill_l);
    } else if (mode == 4) {
        let t = (v_world.y - height_range.x) / max(height_range.y - height_range.x, 1.0);
        col = lin(ramp(t) * (0.45 + 0.55 * max(dot(n, sun), 0.0) / 0.8));
    } else if (mode == 5) {
        let s = degrees(acos(clamp(n.y, -1.0, 1.0)));
        var sc = mix(vec3<f32>(0.15, 0.52, 0.25), vec3<f32>(0.92, 0.78, 0.18), smoothstep(10.0, 20.0, s));
        sc = mix(sc, vec3<f32>(0.88, 0.22, 0.10), smoothstep(22.0, 42.0, s));
        sc = mix(sc, vec3<f32>(0.45, 0.05, 0.45), smoothstep(42.0, 55.0, s));
        col = lin(sc);
    } else if (mode == 6) {
        let w = select(0.0, textureSampleLevel(u_flow, s_linear_clamp, v_world.xz / world_m, 0.0).r, has_flow != 0);
        var fc = vec3<f32>(0.66, 0.62, 0.55) * hill_l;
        fc = mix(fc, vec3<f32>(0.35, 0.62, 0.85), smoothstep(0.35, 0.6, w));
        fc = mix(fc, vec3<f32>(0.05, 0.2, 0.75), smoothstep(0.6, 0.85, w));
        col = lin(fc);
    } else {
        let dd = select(0.0, textureSampleLevel(u_density, s_linear_clamp, v_world.xz / world_m, 0.0).r, has_density != 0);
        var dc = vec3<f32>(0.58, 0.56, 0.52) * hill_l;
        var heat = mix(vec3<f32>(0.15, 0.68, 0.30), vec3<f32>(0.95, 0.82, 0.15), smoothstep(0.05, 0.55, dd));
        heat = mix(heat, vec3<f32>(0.92, 0.14, 0.10), smoothstep(0.55, 0.95, dd));
        dc = mix(dc, heat, smoothstep(0.01, 0.12, dd) * 0.82);
        col = lin(dc);
    }

    if (has_loot == 2) {
        let over = textureSampleLevel(u_loot, s_linear_clamp, v_world.xz / world_m, 0.0);
        col = mix(col, lin(over.rgb * (0.35 + 0.75 * hill_l)), over.a * 0.62);
    } else if (has_loot != 0) {
        let ld = textureSampleLevel(u_loot, s_linear_clamp, v_world.xz / world_m, 0.0).r;
        var lheat = mix(vec3<f32>(0.15, 0.68, 0.30), vec3<f32>(0.95, 0.82, 0.15), smoothstep(0.05, 0.55, ld));
        lheat = mix(lheat, vec3<f32>(0.92, 0.14, 0.10), smoothstep(0.55, 0.95, ld));
        col = mix(col, lin(lheat), smoothstep(0.01, 0.12, ld) * 0.82);
    }

    if (u.grid.x > 0.0) {
        let g = abs(fract(v_world.xz / u.grid.x - 0.5) - 0.5) / max(grid_x_fw, vec2<f32>(1e-5));
        col = mix(col, lin(vec3<f32>(0.1, 0.15, 0.2)), (1.0 - clamp(min(g.x, g.y), 0.0, 1.0)) * 0.35);
    }
    if (u.grid.y > 0.0) {
        let g = abs(fract(v_world.xz / u.grid.y - 0.5) - 0.5) / max(grid_y_fw, vec2<f32>(1e-5));
        col = mix(col, lin(vec3<f32>(1.0, 0.7, 0.2)), (1.0 - clamp(min(g.x, g.y), 0.0, 1.0)) * 0.5);
    }
    if (u.grid.z > 0.0) {
        let g = abs(fract(contour_l - 0.5) - 0.5) / max(contour_fw, 1e-5);
        col = mix(col, lin(vec3<f32>(0.2, 0.1, 0.05)), (1.0 - clamp(g, 0.0, 1.0)) * 0.45 * (1.0 - smoothstep(0.15, 0.5, contour_fw)));
        let major = abs(fract(contour_l / 5.0 - 0.5) - 0.5) / max(contour_m_fw, 1e-5);
        col = mix(col, lin(vec3<f32>(0.16, 0.07, 0.03)), (1.0 - clamp(major * 0.6, 0.0, 1.0)) * 0.6 * (1.0 - smoothstep(0.15, 0.5, contour_m_fw)));
    }
    if (u.grid.w > 0.0) {
        let fw = max(grid_w_fw, vec2<f32>(1e-5));
        let d = abs(fract(v_world.xz / u.grid.w - 0.5) - 0.5) / fw;
        let dmin = min(d.x, d.y);
        let density = max(fw.x, fw.y);
        let fade = 1.0 - smoothstep(0.08, 0.22, density);
        let outer = 1.0 - smoothstep(0.8, 1.8, dmin);
        let core = 1.0 - smoothstep(0.25, 1.05, dmin);
        col = mix(col, lin(vec3<f32>(0.04, 0.06, 0.08)), outer * 0.45 * fade);
        col = mix(col, lin(vec3<f32>(0.92, 0.96, 1.0)), core * 0.80 * fade);
    }
    if (u.brush.z > 0.0) {
        let px = max(brush_px, 1e-5);
        let ring = 1.0 - clamp(abs(bd - u.brush.z) / px, 0.0, 1.0);
        let inner = 1.0 - clamp(abs(bd - u.brush.z * (1.0 - u.brush.w)) / px, 0.0, 1.0);
        let fill = select(0.0, 0.10, bd < u.brush.z);
        col = mix(col, lin(u.brush_color.rgb), max(max(ring, inner * 0.5), fill));
    }
    if (ortho == 0 && mode == 0) {
        let ff = fogFactor(v_world, dist, fog_val, haze_dist, haze_fog, vol_fog_offset, fog_sea);
        let fcol = fogColorDir(v_world, eye, sun, u.fog_color.xyz, u.fog_sun_color.xyz);
        col = mix(col, fcol, ff);
        amb_share *= (1.0 - ff);
    }
    return vec4<f32>(col, amb_share);
}
"#
    )
}

pub(super) fn outside_wgsl() -> String {
    format!(
        "{HEIGHT_WGSL}\n{FOG_WGSL}\n{SEA_WGSL}\n{}",
        r#"
struct OutsideUniforms {
    vp: mat4x4<f32>,
    cam_cell: vec4<f32>,
    eye_world: vec4<f32>,
    sun_fog: vec4<f32>,
    sun_col_haze: vec4<f32>,
    amb_haze: vec4<f32>,
    gnd_col: vec4<f32>,
    bidirect_col: vec4<f32>,
    size_fog: vec4<f32>,
    params0: vec4<f32>,
    params1: vec4<f32>,
    params2: vec4<f32>,
    flags: vec4<i32>,
    fog_color: vec4<f32>,
    fog_sun_color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: OutsideUniforms;
@group(0) @binding(1) var s_repeat: sampler;
@group(0) @binding(2) var s_mirror: sampler;
@group(0) @binding(3) var s_clamp: sampler;

@group(1) @binding(0) var u_height: texture_2d<f32>;
@group(1) @binding(1) var u_outside_sat: texture_2d<f32>;
@group(1) @binding(2) var u_outside_tex: texture_2d<f32>;
@group(1) @binding(3) var u_outside_nopx: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) v_world: vec3<f32>,
    @location(1) v_normal: vec3<f32>,
};

fn ohash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn onoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u2 = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(ohash(i), ohash(i + vec2<f32>(1.0, 0.0)), u2.x),
        mix(ohash(i + vec2<f32>(0.0, 1.0)), ohash(i + vec2<f32>(1.0, 1.0)), u2.x),
        u2.y
    );
}

fn ofbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 4; i = i + 1) {
        v += a * onoise(p);
        p = p * 2.04 + vec2<f32>(13.7, 29.1);
        a *= 0.5;
    }
    return v;
}

fn outsideH(wxz: vec2<f32>) -> f32 {
    let world_m = u.eye_world.w;
    let cell = u.cam_cell.w;
    let edge = clamp(wxz, vec2<f32>(0.0), vec2<f32>(world_m));
    let eh = sampleHeightTexel(u_height, edge / cell, u.size_fog.xy);
    if (u.params2.y == 0.0) { return eh; }
    let d = length(wxz - edge);
    let blend = smoothstep(0.0, 500.0, d);
    let hills = (ofbm(wxz * 0.00075) - 0.44) * 90.0 + (ofbm(wxz * 0.0028) - 0.5) * 18.0;
    return eh + hills * blend;
}

@vertex
fn vs_main(@location(0) a_pos: vec2<f32>) -> VsOut {
    let wxz = a_pos * u.eye_world.w;
    let y = outsideH(wxz);
    let eps = max(u.cam_cell.w * 2.0, 12.0);
    let hx = outsideH(wxz + vec2<f32>(eps, 0.0)) - outsideH(wxz - vec2<f32>(eps, 0.0));
    let hz = outsideH(wxz + vec2<f32>(0.0, eps)) - outsideH(wxz - vec2<f32>(0.0, eps));
    var out: VsOut;
    out.v_normal = normalize(vec3<f32>(-hx, 2.0 * eps, -hz));
    out.v_world = vec3<f32>(wxz.x, y, wxz.y);
    out.pos = u.vp * vec4<f32>(out.v_world - u.cam_cell.xyz, 1.0);
    return out;
}

fn lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let v_world = in.v_world;
    let n = normalize(in.v_normal);
    let eye = u.eye_world.xyz;
    let world_m = u.eye_world.w;
    let dist = distance(v_world, eye);
    let sat_uv = v_world.xz / max(world_m * 0.5, 512.0);
    let sat_sample = textureSample(u_outside_sat, s_mirror, sat_uv).rgb;
    let sat = select(vec3<f32>(0.28, 0.33, 0.22), sat_sample, u.flags.y != 0);
    var alb = sat;
    var bn = n;
    let mode = u.flags.x;
    let ortho = u.params2.w != 0.0;
    let tile = u.params0.y;
    let surface_range = u.params0.z;
    let full_detail_dist = u.params0.w;
    let sea = u.params1.x;
    let tide = u.params1.y;
    let waves = u.params1.z;
    let time = u.params1.w;
    let t_uv = v_world.xz * tile;
    let t_dx = dpdx(t_uv);
    let t_dy = dpdy(t_uv);

    if (mode == 0) {
        let near = 1.0 - smoothstep(select(full_detail_dist, 0.0, ortho), select(surface_range, surface_range * 3.7, ortho), dist);
        if (near > 0.002 && u.flags.z != 0) {
            let dt = textureSampleGrad(u_outside_tex, s_repeat, t_uv, t_dx, t_dy).rgb;
            alb = mix(sat, mix(dt, sat * clamp(dt * 2.0, vec3<f32>(0.4), vec3<f32>(1.6)), 0.45), near);
            if (u.flags.w != 0) {
                let tn = textureSampleGrad(u_outside_nopx, s_repeat, t_uv, t_dx, t_dy).xyz * 2.0 - 1.0;
                bn = normalize(n + vec3<f32>(tn.x, 0.0, tn.y) * near);
            }
        }
        if (u.params2.z != 0.0) {
            let lvl = seaLevel(v_world.xz, sea, tide, waves, time);
            let reach = sea + tide + waves + 0.25;
            var wet = select(1.0 - smoothstep(lvl, max(reach, lvl + 0.05), v_world.y), 1.0, v_world.y < lvl);
            wet *= step(lvl - 40.0, v_world.y);
            let dark = clamp(u.params2.x * 0.48, 0.0, 0.65);
            alb *= mix(1.0, select(1.0 - dark, 1.0 - dark * 1.45, v_world.y < lvl), wet);
        }
        let alb_lin = lin(alb);
        let hemi = u.amb_haze.xyz * (0.55 + 0.45 * clamp(n.y, 0.0, 1.0)) + u.gnd_col.xyz * (0.25 + 0.75 * clamp(-n.y, 0.0, 1.0));
        let ndl = max(dot(bn, u.sun_fog.xyz), 0.0);
        let back = max(dot(bn, -u.sun_fog.xyz), 0.0);
        let amb_lit = alb_lin * hemi;
        var col = amb_lit + alb_lin * u.sun_col_haze.xyz * (ndl + u.bidirect_col.xyz * back * 0.35);
        var amb_share = clamp(dot(amb_lit, vec3<f32>(0.2126, 0.7152, 0.0722)) / max(dot(col, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-4), 0.0, 1.0);
        if (!ortho) {
            let ff = fogFactor(v_world, dist, u.sun_fog.w, u.sun_col_haze.w, u.amb_haze.w, u.size_fog.z, u.size_fog.w);
            let fcol = fogColorDir(v_world, eye, u.sun_fog.xyz, u.fog_color.xyz, u.fog_sun_color.xyz);
            col = mix(col, fcol, ff);
            amb_share *= (1.0 - ff);
        }
        return vec4<f32>(col, amb_share);
    } else {
        return vec4<f32>(lin(sat), 0.0);
    }
}
"#
    )
}

pub(super) fn water_wgsl() -> String {
    format!(
        "{HEIGHT_WGSL}\n{FOG_WGSL}\n{SEA_WGSL}\n{WATER_WGSL}\n{}",
        r#"
struct WaterUniforms {
    vp: mat4x4<f32>,
    cam_cell: vec4<f32>,
    eye_sea: vec4<f32>,
    sun_fog: vec4<f32>,
    sun_col_haze: vec4<f32>,
    amb_haze: vec4<f32>,
    water_deep_fog: vec4<f32>,
    foam_col_fog: vec4<f32>,
    water_col_exp: vec4<f32>,
    size_tide_waves: vec4<f32>,
    wave0: vec4<f32>,
    wave1: vec4<f32>,
    wave2: vec4<f32>,
    flags: vec4<i32>,
    fog_color: vec4<f32>,
    fog_sun_color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: WaterUniforms;
@group(0) @binding(1) var s_ripples: sampler;
@group(1) @binding(0) var u_height: texture_2d<f32>;
@group(1) @binding(1) var u_ripples: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) v_world: vec3<f32>,
};

@vertex
fn vs_main(@location(0) a_pos: vec2<f32>) -> VsOut {
    let q = a_pos * 2.0 - 1.0;
    let p = u.eye_sea.xz + q * abs(q) * abs(q) * u.wave0.y;
    let v_world = vec3<f32>(p.x, seaLevel(p, u.eye_sea.w, u.size_tide_waves.z, u.size_tide_waves.w, u.wave0.x), p.y);
    var pos = u.vp * vec4<f32>(v_world - u.cam_cell.xyz, 1.0);
    pos.z -= pos.w * 0.0002 * smoothstep(200.0, 2500.0, distance(p, u.eye_sea.xz));
    var out: VsOut;
    out.pos = pos;
    out.v_world = v_world;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let v_world = in.v_world;
    let dx = dpdx(v_world.xz);
    let dy = dpdy(v_world.xz);
    let cell = u.cam_cell.w;
    let size = u.size_tide_waves.xy;
    let uv = (v_world.xz / cell + 0.5) / size;
    let on = uv.x > 0.0 && uv.y > 0.0 && uv.x < 1.0 && uv.y < 1.0;
    let depth = select(100.0, v_world.y - sampleHeightTexel(u_height, v_world.xz / cell, size), on);
    if (depth < -0.05) { discard; }
    let w = v_world.xz;
    let time = u.wave0.x;
    let lace = vnoise(w * 0.9 + vec2<f32>(time * 0.05, 0.0)) * 0.6 + vnoise(w * 2.7 - vec2<f32>(0.0, time * 0.08)) * 0.4;
    let rising = 0.5 + 0.5 * cos(time * 0.70 - dot(w, vec2<f32>(0.0314, 0.0236)));
    let edge = 1.0 - smoothstep(0.0, 0.18 + 0.25 * rising, depth);
    let band = (1.0 - smoothstep(0.1, 0.9, depth)) * smoothstep(0.5, 0.8, lace);
    let foam = clamp(edge * smoothstep(0.2, 0.8, lace) + band * 0.5, 0.0, 0.85) * u.wave2.y * step(0.0, u.size_tide_waves.w + 0.001);
    return shadeWater(
        v_world, depth, foam, u.wave2.x, u.water_col_exp.xyz, clamp(u.wave2.z / 0.25, 0.1, 3.0), vec2<f32>(0.0), dx, dy,
        u.eye_sea.xyz, u.flags.y != 0, u.sun_fog.xyz, u.sun_col_haze.xyz, time,
        u.sun_fog.w, u.sun_col_haze.w, u.amb_haze.w, u.water_deep_fog.w, u.foam_col_fog.w,
        u.wave0.z, u.wave0.w, u.flags.x, u.wave1.x,
        u.foam_col_fog.xyz, u.wave1.y, u.wave1.z, u.wave1.w, u.wave2.w,
        u_ripples, s_ripples, u.fog_color, u.fog_sun_color,
    );
}
"#
    )
}

const MESH_TYPES_WGSL: &str = r#"
struct MeshFrameUniforms {
    vp: mat4x4<f32>,
    inv_vp: mat4x4<f32>,
    lights: array<mat4x4<f32>, 3>,
    csm_splits: vec4<f32>,
    csm_biases: vec4<f32>,
    cam_cell: vec4<f32>,
    eye_exp: vec4<f32>,
    sun_fog: vec4<f32>,
    sun_col_haze: vec4<f32>,
    amb_haze: vec4<f32>,
    gnd_vw: vec4<f32>,
    bidirect_vh: vec4<f32>,
    water_deep_fog: vec4<f32>,
    foam_col_fog: vec4<f32>,
    size_time_bias: vec4<f32>,
    wave0: vec4<f32>,
    wave1: vec4<f32>,
    flags: vec4<i32>,
    fog_color: vec4<f32>,
    fog_sun_color: vec4<f32>,
};

struct MeshDrawUniforms {
    pond_body: vec4<f32>,
    pond_fx_alpha_clip: vec4<f32>,
    flags: vec4<f32>,
};

struct MatUniforms {
    xf: array<vec4<f32>, 15>,
    xo: array<vec4<f32>, 15>,
    mc: array<vec4<f32>, 5>,
    inv: array<vec4<f32>, 15>,
    swizzle: array<vec4<u32>, 15>,
    top_f0: vec4<f32>,
    power_cut: vec4<f32>,
    mode_tex: vec4<i32>,
};

struct MeshVsIn {
    @location(0) a_pos: vec3<f32>,
    @location(1) a_normal: vec3<f32>,
    @location(2) a_uv: vec2<f32>,
    @location(7) a_uv2: vec2<f32>,
    @location(3) i_r0: vec4<f32>,
    @location(4) i_r1: vec4<f32>,
    @location(5) i_r2: vec4<f32>,
    @location(6) i_tint: vec4<f32>,
};

struct MeshVsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) v_n: vec3<f32>,
    @location(1) v_uv: vec2<f32>,
    @location(2) v_uv2: vec2<f32>,
    @location(3) v_world: vec3<f32>,
    @location(4) v_round: vec3<f32>,
    @location(5) @interpolate(flat) v_tint: vec4<f32>,
    @location(6) @interpolate(flat) v_flow: vec3<f32>,
};
"#;

const MESH_MAT_HELPERS_WGSL: &str = r#"
fn UV(i: i32, uv1: vec2<f32>, uv2: vec2<f32>) -> vec2<f32> {
    let xo = m.xo[i];
    let xf = m.xf[i];
    let b = select(uv1, uv2, (xo.z % 2.0) > 0.5);
    return vec2<f32>(xf.x * b.x + xf.z * b.y + xo.x, xf.y * b.x + xf.w * b.y + xo.y);
}

fn pick_ch(v: vec4<f32>, s: u32) -> f32 {
    if (s == 0u) { return v.r; }
    if (s == 1u) { return v.g; }
    if (s == 2u) { return v.b; }
    if (s == 3u) { return v.a; }
    return 1.0;
}

fn apply_swizzle(v: vec4<f32>, i: i32) -> vec4<f32> {
    let sw = m.swizzle[i];
    let r = vec4<f32>(pick_ch(v, sw.x), pick_ch(v, sw.y), pick_ch(v, sw.z), pick_ch(v, sw.w));
    return mix(r, vec4<f32>(1.0) - r, m.inv[i]);
}

fn T(tex: texture_2d<f32>, i: i32, uv1: vec2<f32>, uv2: vec2<f32>) -> vec4<f32> {
    return apply_swizzle(textureSample(tex, s_tex, UV(i, uv1, uv2)), i);
}

fn Tgrad(tex: texture_2d<f32>, i: i32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    return apply_swizzle(textureSampleGrad(tex, s_tex, uv, dx, dy), i);
}

fn bump(N: vec3<f32>, m_n: vec3<f32>, p1: vec3<f32>, p2: vec3<f32>, a: vec2<f32>, b: vec2<f32>) -> vec3<f32> {
    let r1 = cross(p2, N);
    let r2 = cross(N, p1);
    let T_v = r1 * a.x + r2 * b.x;
    let B_v = r1 * a.y + r2 * b.y;
    let k = max(dot(T_v, T_v), dot(B_v, B_v));
    if (k <= 0.0) { return N; }
    let invk = 1.0 / sqrt(k);
    return normalize(T_v * invk * m_n.x + B_v * invk * m_n.y + N * m_n.z);
}

fn lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn under_macro(c: vec3<f32>, mc: vec4<f32>) -> vec3<f32> {
    return mix(c, lin(mc.rgb), mc.a);
}

fn macro_tint(tex: texture_2d<f32>, i: i32, uv: vec2<f32>, mc: vec4<f32>) -> vec3<f32> {
    let mean = lin(apply_swizzle(textureSampleLevel(tex, s_tex, uv, 100.0), i).rgb);
    return mix(vec3<f32>(1.0), min(lin(mc.rgb) / max(mean, vec3<f32>(0.0001)), vec3<f32>(2.0)), mc.a);
}
"#;

pub(super) fn mesh_wgsl() -> String {
    format!(
        "{MESH_TYPES_WGSL}\n{HEIGHT_WGSL}\n{FOG_WGSL}\n{CSM_SHADOW_WGSL}\n{WATER_WGSL}\n{}\n{MESH_MAT_HELPERS_WGSL}\n{}",
        r#"
@group(0) @binding(0) var<uniform> u: MeshFrameUniforms;
@group(0) @binding(1) var s_tex: sampler;
@group(0) @binding(2) var s_shadow: sampler_comparison;
@group(0) @binding(3) var s_env: sampler;

@group(1) @binding(0) var u_height: texture_2d<f32>;
@group(1) @binding(1) var u_shadow: texture_depth_2d_array;
@group(1) @binding(2) var u_env_tex: texture_2d<f32>;
@group(1) @binding(3) var u_ripples: texture_2d<f32>;

@group(2) @binding(0) var<uniform> d: MeshDrawUniforms;

@group(3) @binding(0) var<uniform> m: MatUniforms;
@group(3) @binding(1) var u_tex: texture_2d<f32>;
@group(3) @binding(2) var u_m1: texture_2d<f32>;
@group(3) @binding(3) var u_m2: texture_2d<f32>;
@group(3) @binding(4) var u_m3: texture_2d<f32>;
@group(3) @binding(5) var u_m4: texture_2d<f32>;
@group(3) @binding(6) var u_m5: texture_2d<f32>;
@group(3) @binding(7) var u_m6: texture_2d<f32>;
@group(3) @binding(8) var u_m7: texture_2d<f32>;
@group(3) @binding(9) var u_m8: texture_2d<f32>;
@group(3) @binding(10) var u_m9: texture_2d<f32>;
@group(3) @binding(11) var u_m10: texture_2d<f32>;
@group(3) @binding(12) var u_m11: texture_2d<f32>;
@group(3) @binding(13) var u_m12: texture_2d<f32>;
@group(3) @binding(14) var u_m13: texture_2d<f32>;
@group(3) @binding(15) var u_m14: texture_2d<f32>;
"#,
        r#"
@vertex
fn vs_main(in: MeshVsIn) -> MeshVsOut {
    let p = vec4<f32>(in.a_pos, 1.0);
    let len = vec3<f32>(in.i_r0.z, in.i_r1.z, in.i_r2.z);
    let lz = max(length(len), 1e-4);
    let dir = len / lz;
    let down = select(1.0, -1.0, dir.y > 0.002);
    let fd = normalize(dir.xz + vec2<f32>(1e-5)) * down;
    var v_world = vec3<f32>(dot(in.i_r0, p), dot(in.i_r1, p), dot(in.i_r2, p));
    let n = vec4<f32>(in.a_normal, 0.0);
    var v_n = normalize(vec3<f32>(dot(in.i_r0, n), dot(in.i_r1, n), dot(in.i_r2, n)));
    let conform = i32(d.flags.y);
    if (conform != 0) {
        let size = u.size_time_bias.xy;
        let cell = u.cam_cell.w;
        let ground = sampleHeightTexel(u_height, v_world.xz / cell, size);
        let org_ground = sampleHeightTexel(u_height, vec2<f32>(in.i_r0.w, in.i_r2.w) / cell, size);
        let raised = max(in.i_r1.w - org_ground, 0.0);
        let above = in.a_pos.y * length(vec3<f32>(in.i_r0.y, in.i_r1.y, in.i_r2.y)) + raised + d.flags.x;
        v_world.y = ground + above + 0.05 + distance(v_world, u.eye_exp.xyz) * 0.0008;
        let hx = sampleHeightTexel(u_height, (v_world.xz + vec2<f32>(cell, 0.0)) / cell, size)
               - sampleHeightTexel(u_height, (v_world.xz - vec2<f32>(cell, 0.0)) / cell, size);
        let hz = sampleHeightTexel(u_height, (v_world.xz + vec2<f32>(0.0, cell)) / cell, size)
               - sampleHeightTexel(u_height, (v_world.xz - vec2<f32>(0.0, cell)) / cell, size);
        v_n = normalize(vec3<f32>(-hx, 2.0 * cell, -hz));
    }
    let r = vec3<f32>(in.a_pos.x, 0.0, in.a_pos.z);
    let s = vec4<f32>(normalize(vec3<f32>(r.x, length(r) * 0.55 + 0.35, r.z)), 0.0);
    var out: MeshVsOut;
    out.v_flow = vec3<f32>(fd, clamp(0.55 + abs(dir.y) * 25.0, 0.55, 2.5));
    out.v_world = v_world;
    out.v_n = v_n;
    out.v_round = vec3<f32>(dot(in.i_r0, s), dot(in.i_r1, s), dot(in.i_r2, s));
    out.v_uv = in.a_uv;
    out.v_uv2 = in.a_uv2;
    out.v_tint = in.i_tint;
    out.pos = u.vp * vec4<f32>(v_world - u.cam_cell.xyz, 1.0);
    return out;
}

fn shadow(v_world: vec3<f32>, n: vec3<f32>, dist: f32) -> f32 {
    if (u.flags.y == 0) { return 1.0; }
    return sampleCsm(v_world, n, dist, 0.14, u.lights, u.csm_splits, u.csm_biases, u_shadow, s_shadow);
}

// Set for opaque pipelines: alpha stores ambient-light share for ambient-only HBAO+.
override marks_leaves: bool = false;

@fragment
fn fs_main(in: MeshVsOut, @builtin(front_facing) ccw: bool) -> @location(0) vec4<f32> {
    let v_world = in.v_world;
    let clip_y = d.pond_fx_alpha_clip.w;
    if (v_world.y > clip_y || (ccw && m.mode_tex.z != 0)) { discard; }

    let p1 = dpdx(v_world);
    let p2 = dpdy(v_world);
    let uv0 = UV(0, in.v_uv, in.v_uv2);
    let uv0_dx = dpdx(uv0);
    let uv0_dy = dpdy(uv0);
    let uv1 = UV(1, in.v_uv, in.v_uv2);
    let uv1_dx = dpdx(uv1);
    let uv1_dy = dpdy(uv1);
    let uv_raw_dx = dpdx(in.v_uv);
    let uv_raw_dy = dpdy(in.v_uv);
    let water_dx = dpdx(v_world.xz);
    let water_dy = dpdy(v_world.xz);
    let water_px = max(length(fwidth(v_world.xz)), 1e-4);

    let eye = u.eye_exp.xyz;
    let sun = u.sun_fog.xyz;
    let fog = u.sun_fog.w;
    let sun_col = u.sun_col_haze.xyz;
    let haze_dist = u.sun_col_haze.w;
    let amb = u.amb_haze.xyz;
    let haze_fog = u.amb_haze.w;
    let gnd = u.gnd_vw.xyz;
    let bidir = u.bidirect_vh.xyz;
    let time = u.size_time_bias.z;
    let mode = m.mode_tex.x;
    let textured = select(m.mode_tex.y, 0, d.flags.w != 0.0);

    if (mode == 3) {
        let depth = v_world.y - sampleHeightTexel(u_height, v_world.xz / u.cam_cell.w, u.size_time_bias.xy);
        let det = uv_raw_dx.x * uv_raw_dy.y - uv_raw_dx.y * uv_raw_dy.x;
        let tv = (-uv_raw_dy.x * water_dx + uv_raw_dx.x * water_dy) / select(1.0, det, abs(det) > 1e-10);
        let fd = select(in.v_flow.xy, normalize(tv), abs(det) > 1e-10 && dot(tv, tv) > 1e-10);
        let fc = vec2<f32>(-fd.y, fd.x);
        let px = max(water_px, 1e-3);
        let fade = 1.0 - smoothstep(0.08, 0.5, px);
        var sg = vec2<f32>(0.0);
        var streak = 0.0;
        if (fade > 0.0) {
            let speed = in.v_flow.z;
            for (var i = 0; i < 2; i = i + 1) {
                let sc = select(2.3, 1.0, i == 0);
                let sp = speed * select(1.35, 1.0, i == 0);
                let q = vec2<f32>(dot(v_world.xz, fd) - time * sp, dot(v_world.xz, fc)) * vec2<f32>(0.45, 1.6) * sc;
                let e = 0.05;
                let h0 = vnoise(q);
                let hx = vnoise(q + vec2<f32>(e, 0.0));
                let hy = vnoise(q + vec2<f32>(0.0, e));
                let dd = vec2<f32>((hx - h0) / e * 0.45 * sc, (hy - h0) / e * 1.6 * sc) * select(0.045, 0.09, i == 0);
                sg += fd * dd.x + fc * dd.y;
                streak += h0 * select(0.35, 0.65, i == 0);
            }
            sg *= fade * clamp(speed * 0.8 - 0.1, 0.0, 1.0);
        }
        let foam = smoothstep(0.72, 0.95, streak) * 0.12 * fade * smoothstep(0.6, 1.5, in.v_flow.z);
        let wave = d.pond_fx_alpha_clip.x;
        var wcol = shadeWater(
            v_world, max(depth, 0.3), foam, max(d.pond_body.a, 0.1), d.pond_body.rgb, wave * 2.2, sg * step(0.01, wave), water_dx, water_dy,
            eye, u.flags.x != 0, sun, sun_col, time,
            fog, haze_dist, haze_fog, u.water_deep_fog.w, u.foam_col_fog.w,
            u.wave0.x, u.wave0.y, u.flags.w, u.wave0.z,
            u.foam_col_fog.xyz, u.wave0.w, u.wave1.x, u.wave1.y, u.wave1.z,
            u_ripples, s_env, u.fog_color, u.fog_sun_color,
        );
        let wt = textureSampleLevel(u_tex, s_tex, v_world.xz / 18.0, 0.0);
        if (d.pond_fx_alpha_clip.y > 0.001 && textured != 0) {
            let lightc = amb + sun_col * max(sun.y, 0.0);
            let tc = lin(wt.rgb) * lightc;
            let k = select(d.pond_fx_alpha_clip.y * clamp(wt.a, 0.0, 1.0), d.pond_fx_alpha_clip.y, wave < 0.01);
            wcol = vec4<f32>(mix(wcol.rgb, tc, k), mix(wcol.a, 1.0, k));
        }
        return wcol;
    }

    let dist = distance(v_world, eye);
    let decal = d.flags.z != 0.0;
    let cut_u = m.power_cut.y;
    let cut = select(select(mix(0.42, 0.1, clamp(dist / 350.0, 0.0, 1.0)), cut_u, cut_u > 0.0), 0.02, decal);
    let G = normalize(in.v_n);
    var N = G;
    let V = select(normalize(eye - v_world), vec3<f32>(0.0, 1.0, 0.0), u.flags.x != 0);
    var c = vec4<f32>(0.62, 0.62, 0.6, 1.0);
    var ao = 1.0;
    var shade = 1.0;
    var gloss = 32.0;
    var smoothness = 0.5;
    var spec = vec3<f32>(0.0);
    var kE = vec3<f32>(0.0);
    var kA = vec3<f32>(1.0);
    var kD = vec3<f32>(1.0);
    var kF = vec3<f32>(0.0);
    let lit_sides = mode != 0 && mode != 4;
    if (lit_sides && dot(N, V) < 0.0) { N = -N; }
    if (mode != 0) { kE = m.mc[0].xyz; kA = m.mc[1].xyz; kD = m.mc[2].xyz; kF = m.mc[3].xyz; }

    if (mode == 1) {
        c = T(u_tex, 0, in.v_uv, in.v_uv2);
        if (c.a < cut) { discard; }
        let mc_t = T(u_m3, 3, in.v_uv, in.v_uv2);
        var dt = T(u_m2, 2, in.v_uv, in.v_uv2).rgb;
        if (m.xo[2].z > 1.5) { dt = lin(dt); }
        c = vec4<f32>(under_macro(lin(c.rgb), mc_t) * dt * 2.0, c.a);
        let as_t = T(u_m4, 4, in.v_uv, in.v_uv2);
        ao = as_t.g;
        shade = as_t.b;
        let s_t = T(u_m5, 5, in.v_uv, in.v_uv2);
        spec = m.mc[4].xyz * s_t.g;
        gloss = max(m.power_cut.x * s_t.b, 1.0);
        smoothness = s_t.b;
        N = bump(N, T(u_m1, 1, in.v_uv, in.v_uv2).xyz * 2.0 - 1.0, p1, p2, uv1_dx, uv1_dy);
    } else if (mode == 2) {
        let uv2_v = UV(2, in.v_uv, in.v_uv2); let uv2_dx = dpdx(uv2_v); let uv2_dy = dpdy(uv2_v);
        let uv3_v = UV(3, in.v_uv, in.v_uv2); let uv3_dx = dpdx(uv3_v); let uv3_dy = dpdy(uv3_v);
        let uv7_v = UV(7, in.v_uv, in.v_uv2); let uv7_dx = dpdx(uv7_v); let uv7_dy = dpdy(uv7_v);
        let uv8_v = UV(8, in.v_uv, in.v_uv2); let uv8_dx = dpdx(uv8_v); let uv8_dy = dpdy(uv8_v);
        let uv9_v = UV(9, in.v_uv, in.v_uv2); let uv9_dx = dpdx(uv9_v); let uv9_dy = dpdy(uv9_v);
        let uv10_v = UV(10, in.v_uv, in.v_uv2); let uv10_dx = dpdx(uv10_v); let uv10_dy = dpdy(uv10_v);
        let uv11_v = UV(11, in.v_uv, in.v_uv2); let uv11_dx = dpdx(uv11_v); let uv11_dy = dpdy(uv11_v);
        let uv12_v = UV(12, in.v_uv, in.v_uv2); let uv12_dx = dpdx(uv12_v); let uv12_dy = dpdy(uv12_v);
        let uv13_v = UV(13, in.v_uv, in.v_uv2); let uv13_dx = dpdx(uv13_v); let uv13_dy = dpdy(uv13_v);
        let uv14_v = UV(14, in.v_uv, in.v_uv2); let uv14_dx = dpdx(uv14_v); let uv14_dy = dpdy(uv14_v);

        var mm = T(u_m4, 4, in.v_uv, in.v_uv2);
        var w = vec4<f32>((1.0 - mm.r) * (1.0 - mm.g) * (1.0 - mm.b), mm.r * (1.0 - mm.g) * (1.0 - mm.b), mm.g * (1.0 - mm.b), mm.b);
        if (m.top_f0.x >= 0.0) {
            let only = vec4<f32>(
                select(0.0, 1.0, m.top_f0.x == 0.0),
                select(0.0, 1.0, m.top_f0.x == 1.0),
                select(0.0, 1.0, m.top_f0.x == 2.0),
                select(0.0, 1.0, m.top_f0.x == 3.0),
            );
            w = mix(w, only, smoothstep(m.top_f0.z, m.top_f0.y, G.y));
        }
        let base = w.x;
        let mr = w.y; let mg = w.z; let mb = w.w;
        let b0 = base > 0.001; let b1 = mr > 0.001; let b2 = mg > 0.001; let b3 = mb > 0.001;
        var d0 = select(vec4<f32>(0.5, 0.0, 0.0, 1.0), Tgrad(u_m11, 11, uv11_v, uv11_dx, uv11_dy), b0);
        var d1 = select(vec4<f32>(0.5, 0.0, 0.0, 1.0), Tgrad(u_m12, 12, uv12_v, uv12_dx, uv12_dy), b1);
        var d2 = select(vec4<f32>(0.5, 0.0, 0.0, 1.0), Tgrad(u_m13, 13, uv13_v, uv13_dx, uv13_dy), b2);
        var d3 = select(vec4<f32>(0.5, 0.0, 0.0, 1.0), Tgrad(u_m14, 14, uv14_v, uv14_dx, uv14_dy), b3);
        if (m.xo[11].z > 1.5) { d0.r = 0.5; }
        if (m.xo[12].z > 1.5) { d1.r = 0.5; }
        if (m.xo[13].z > 1.5) { d2.r = 0.5; }
        if (m.xo[14].z > 1.5) { d3.r = 0.5; }
        let mc_t = T(u_m5, 5, in.v_uv, in.v_uv2);
        var rgb_acc = vec3<f32>(0.0);
        if (b0) { rgb_acc += lin(Tgrad(u_tex, 0, uv0, uv0_dx, uv0_dy).rgb) * macro_tint(u_tex, 0, uv0, mc_t) * d0.r * 2.0 * base; }
        if (b1) { rgb_acc += lin(Tgrad(u_m1, 1, uv1, uv1_dx, uv1_dy).rgb) * macro_tint(u_m1, 1, uv1, mc_t) * d1.r * 2.0 * mr; }
        if (b2) { rgb_acc += lin(Tgrad(u_m2, 2, uv2_v, uv2_dx, uv2_dy).rgb) * macro_tint(u_m2, 2, uv2_v, mc_t) * d2.r * 2.0 * mg; }
        if (b3) { rgb_acc += lin(Tgrad(u_m3, 3, uv3_v, uv3_dx, uv3_dy).rgb) * macro_tint(u_m3, 3, uv3_v, mc_t) * d3.r * 2.0 * mb; }
        c = vec4<f32>(rgb_acc, 1.0);
        spec = m.mc[4].xyz * (d0.g * base + d1.g * mr + d2.g * mg + d3.g * mb);
        smoothness = d0.b * base + d1.b * mr + d2.b * mg + d3.b * mb;
        gloss = max(m.power_cut.x * smoothness, 1.0);
        let as_t = T(u_m6, 6, in.v_uv, in.v_uv2);
        ao = as_t.g;
        shade = as_t.b;
        var n_acc = vec3<f32>(0.0);
        if (b0) { n_acc += Tgrad(u_m7, 7, uv7_v, uv7_dx, uv7_dy).xyz * base; }
        if (b1) { n_acc += Tgrad(u_m8, 8, uv8_v, uv8_dx, uv8_dy).xyz * mr; }
        if (b2) { n_acc += Tgrad(u_m9, 9, uv9_v, uv9_dx, uv9_dy).xyz * mg; }
        if (b3) { n_acc += Tgrad(u_m10, 10, uv10_v, uv10_dx, uv10_dy).xyz * mb; }
        N = bump(N, n_acc * 2.0 - 1.0, p1, p2, uv0_dx, uv0_dy);
    } else if (mode == 4) {
        c = T(u_tex, 0, in.v_uv, in.v_uv2);
        if (c.a < cut) { discard; }
        let mc_t = T(u_m3, 3, in.v_uv, in.v_uv2);
        c = vec4<f32>(lin(c.rgb) * min(mc_t.rgb * 2.0, vec3<f32>(1.0)), c.a);
        ao = 0.55 + 0.45 * mc_t.a;
        if (in.v_tint.a < 0.0) {
            let l = dot(c.rgb, vec3<f32>(0.3, 0.5, 0.2));
            c = vec4<f32>(mix(c.rgb, lin(in.v_tint.rgb) * clamp(l / 0.12, 0.5, 1.8), -in.v_tint.a), c.a);
            N = normalize(mix(N, vec3<f32>(0.0, 1.0, 0.0), 0.8));
        } else {
            N = normalize(mix(N, normalize(in.v_round), 0.3));
        }
        N = bump(N, T(u_m1, 1, in.v_uv, in.v_uv2).xyz * 2.0 - 1.0, p1, p2, uv1_dx, uv1_dy);
    } else if (mode == 6) {
        c = T(u_tex, 0, in.v_uv, in.v_uv2);
        if (c.a < cut) { discard; }
        c = vec4<f32>(lin(c.rgb) * min(T(u_m3, 3, in.v_uv, in.v_uv2).rgb * 2.0, vec3<f32>(1.0)), c.a);
        N = bump(N, T(u_m1, 1, in.v_uv, in.v_uv2).xyz * 2.0 - 1.0, p1, p2, uv1_dx, uv1_dy);
    } else if (mode == 5) {
        c = T(u_tex, 0, in.v_uv, in.v_uv2);
        c = vec4<f32>(lin(c.rgb), c.a);
        spec = max(m.mc[4].xyz, vec3<f32>(0.25));
        gloss = max(m.power_cut.x, 48.0);
        smoothness = 1.0;
    } else if (textured != 0) {
        c = apply_swizzle(textureSampleGrad(u_tex, s_tex, in.v_uv, uv_raw_dx, uv_raw_dy), 0);
        if (c.a < cut) { discard; }
        c = vec4<f32>(lin(c.rgb), c.a);
    } else if (in.v_tint.a > 0.0 && in.v_tint.a < 0.99) {
        c = vec4<f32>(lin(in.v_tint.rgb), c.a);
    } else {
        c = vec4<f32>(lin(c.rgb), c.a);
    }

    var ndl = select(abs(dot(N, sun)), max(dot(N, sun), 0.0), lit_sides);
    var sh = select(mix(1.0, shadow(v_world, vec3<f32>(0.0, 1.0, 0.0), dist), 0.35), shadow(v_world, N, dist), lit_sides);
    if (mode == 4) {
        let d_sun = dot(N, sun);
        sh = shadow(v_world, sun * 0.65, dist);
        let trans = 0.22 * max(-d_sun, 0.0) * (0.15 + 0.85 * sh) * (0.35 + 0.65 * pow(max(dot(V, -sun), 0.0), 2.0));
        ndl = max((d_sun + 0.16) / 1.16, 0.0) + trans;
    }
    let back = max(dot(N, -sun), 0.0);
    let hemi = amb * select(0.72, 0.52 + 0.48 * clamp(N.y, 0.0, 1.0), lit_sides)
             + gnd * clamp(-N.y, 0.0, 1.0);
    let amb_lit = c.rgb * hemi * ao * kA;
    let dir_lit = c.rgb * (sun_col * (kD * ndl * sh * shade + bidir * back * 0.18 * (0.25 + 0.75 * sh) + kF * (0.06 + 0.94 * sh)) + kE);
    var lit = amb_lit + dir_lit;
    var alpha = select(d.pond_fx_alpha_clip.z, c.a, decal);
    let strength = max(spec.r, max(spec.g, spec.b));
    if (strength > 0.0) {
        let H = normalize(V + sun);
        let focus = clamp((gloss + 2.0) / 16.0, 0.08, 4.0);
        lit += sun_col * spec * focus * pow(max(dot(N, H), 0.0), gloss) * sh * step(0.0, dot(N, sun));
        let f = m.top_f0.w + (1.0 - m.top_f0.w) * pow(1.0 - max(dot(N, V), 0.0), 5.0);
        let sm = clamp(smoothness, 0.0, 1.0);
        let env = environment(normalize(mix(reflect(-V, N), N, (1.0 - sm) * 0.6)), sun.y, u.flags.z, u_env_tex, s_env, u.fog_color.xyz);
        if (mode == 5) {
            lit = mix(lit, env, f);
            alpha = max(c.a, f);
        } else {
            lit += env * mix(vec3<f32>(1.0), c.rgb * 2.0, 0.6) * min(f, 0.6) * min(strength, 1.0) * 0.45 * ao * (0.15 + 0.85 * sm * sm);
        }
    }
    if (in.v_tint.a >= 0.99) {
        lit = mix(lit, lin(in.v_tint.rgb), 0.55);
    }
    let ff = select(fogFactor(v_world, dist, fog, haze_dist, haze_fog, u.water_deep_fog.w, u.foam_col_fog.w), 0.0, u.flags.x != 0);
    let fcol = fogColorDir(v_world, eye, sun, u.fog_color.xyz, u.fog_sun_color.xyz);
    let shown = mix(lit, fcol, ff);
    if (marks_leaves) {
        let al = dot(amb_lit, vec3<f32>(0.2126, 0.7152, 0.0722));
        let tl = dot(lit, vec3<f32>(0.2126, 0.7152, 0.0722));
        var amb_share = clamp(al / max(tl, 1e-4), 0.0, 1.0) * (1.0 - ff);
        if (mode == 4) { amb_share *= 0.72; }
        alpha = amb_share;
    }
    return vec4<f32>(shown, select(alpha, 1.0, !marks_leaves && in.v_tint.a >= 0.99));
}
"#
    )
}

/// C1 Terrain-Depth Projected Road & Ground-Decal Shader.
///
/// Renders closed vertical triangular prisms (back faces only, `CullMode::Front`, depth test
/// `GreaterEqual` against terrain depth, depth write OFF) immediately after terrain and before
/// buildings/props. Each fragment reads the exact terrain depth, reconstructs world position `W`
/// via eye-relative `inv_vp`, tests exact watertight 2D barycentric inclusion in the source road
/// triangle `(p0.xz, p1.xz, p2.xz)`, computes terrain slope normals + road normal mapping, and
/// blends seamlessly over the terrain — guaranteeing zero terrain poke-through at every LOD.
pub(super) fn road_project_wgsl() -> String {
    format!(
        "{MESH_TYPES_WGSL}\n{HEIGHT_WGSL}\n{FOG_WGSL}\n{CSM_SHADOW_WGSL}\n{WATER_WGSL}\n{}\n{MESH_MAT_HELPERS_WGSL}\n{}",
        r#"
@group(0) @binding(0) var<uniform> u: MeshFrameUniforms;
@group(0) @binding(1) var s_tex: sampler;
@group(0) @binding(2) var s_shadow: sampler_comparison;
@group(0) @binding(3) var s_env: sampler;

@group(1) @binding(0) var u_height: texture_2d<f32>;
@group(1) @binding(1) var u_shadow: texture_depth_2d_array;
@group(1) @binding(2) var u_env_tex: texture_2d<f32>;
@group(1) @binding(3) var u_terrain_depth: texture_depth_2d;

@group(2) @binding(0) var<uniform> d: MeshDrawUniforms;

@group(3) @binding(0) var<uniform> m: MatUniforms;
@group(3) @binding(1) var u_tex: texture_2d<f32>;
@group(3) @binding(2) var u_m1: texture_2d<f32>;
@group(3) @binding(3) var u_m2: texture_2d<f32>;
@group(3) @binding(4) var u_m3: texture_2d<f32>;
@group(3) @binding(5) var u_m4: texture_2d<f32>;
@group(3) @binding(6) var u_m5: texture_2d<f32>;
@group(3) @binding(7) var u_m6: texture_2d<f32>;
@group(3) @binding(8) var u_m7: texture_2d<f32>;
@group(3) @binding(9) var u_m8: texture_2d<f32>;
@group(3) @binding(10) var u_m9: texture_2d<f32>;
@group(3) @binding(11) var u_m10: texture_2d<f32>;
@group(3) @binding(12) var u_m11: texture_2d<f32>;
@group(3) @binding(13) var u_m12: texture_2d<f32>;
@group(3) @binding(14) var u_m13: texture_2d<f32>;
@group(3) @binding(15) var u_m14: texture_2d<f32>;

struct PrismVsIn {
    /// xyz = local prism corner, w = -1 (bottom) or +1 (top)
    @location(0) a_corner: vec4<f32>,
    /// local triangle vertices p0.xz, p1.xz
    @location(1) a_p01: vec4<f32>,
    /// local p2.xz, vertical margin, unused
    @location(2) a_p2_m: vec4<f32>,
    @location(3) i_r0: vec4<f32>,
    @location(4) i_r1: vec4<f32>,
    @location(5) i_r2: vec4<f32>,
    @location(6) i_tint: vec4<f32>,
    @location(7) a_uv01: vec4<f32>,
    @location(8) a_uv2_0: vec4<f32>,
    @location(9) a_uv2_12: vec4<f32>,
};

struct PrismVsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) v_p01: vec4<f32>,
    @location(1) @interpolate(flat) v_p2_y: vec4<f32>,
    @location(2) @interpolate(flat) v_uv01: vec4<f32>,
    @location(3) @interpolate(flat) v_uv2_0: vec4<f32>,
    @location(4) @interpolate(flat) v_uv2_12: vec4<f32>,
    @location(5) @interpolate(flat) v_tint: vec4<f32>,
};
"#,
        r#"
fn toWorldXz(local_xz: vec2<f32>, r0: vec4<f32>, r2: vec4<f32>) -> vec2<f32> {
    let p = vec4<f32>(local_xz.x, 0.0, local_xz.y, 1.0);
    return vec2<f32>(dot(r0, p), dot(r2, p));
}

@vertex
fn vs_main(in: PrismVsIn) -> PrismVsOut {
    let p0 = toWorldXz(in.a_p01.xy, in.i_r0, in.i_r2);
    let p1 = toWorldXz(in.a_p01.zw, in.i_r0, in.i_r2);
    let p2 = toWorldXz(in.a_p2_m.xy, in.i_r0, in.i_r2);
    let pc = (p0 + p1 + p2) * (1.0 / 3.0);
    let size = u.size_time_bias.xy;
    let cell = u.cam_cell.w;
    let h0 = sampleHeightTexel(u_height, p0 / cell, size);
    let h1 = sampleHeightTexel(u_height, p1 / cell, size);
    let h2 = sampleHeightTexel(u_height, p2 / cell, size);
    let hc = sampleHeightTexel(u_height, pc / cell, size);
    // Margin encloses terrain crests, valleys, and coarse terrain LOD deviations cleanly.
    let margin = max(in.a_p2_m.z, 6.0);
    let h_min = min(min(h0, h1), min(h2, hc)) - margin;
    let h_max = max(max(h0, h1), max(h2, hc)) + margin;
    let c_xz = toWorldXz(in.a_corner.xz, in.i_r0, in.i_r2);
    let c_y = select(h_min, h_max, in.a_corner.w > 0.0);
    let v_world = vec3<f32>(c_xz.x, c_y, c_xz.y);
    var out: PrismVsOut;
    out.pos = u.vp * vec4<f32>(v_world - u.cam_cell.xyz, 1.0);
    out.v_p01 = vec4<f32>(p0, p1);
    out.v_p2_y = vec4<f32>(p2, h_min, h_max);
    out.v_uv01 = in.a_uv01;
    out.v_uv2_0 = in.a_uv2_0;
    out.v_uv2_12 = in.a_uv2_12;
    out.v_tint = in.i_tint;
    return out;
}

fn normalAt(p: vec2<f32>) -> vec3<f32> {
    let cell = u.cam_cell.w;
    let size = u.size_time_bias.xy;
    let hx = sampleHeightTexel(u_height, (p + vec2<f32>(cell, 0.0)) / cell, size)
           - sampleHeightTexel(u_height, (p - vec2<f32>(cell, 0.0)) / cell, size);
    let hz = sampleHeightTexel(u_height, (p + vec2<f32>(0.0, cell)) / cell, size)
           - sampleHeightTexel(u_height, (p - vec2<f32>(0.0, cell)) / cell, size);
    return normalize(vec3<f32>(-hx, 2.0 * cell, -hz));
}

fn edgePass(a: vec2<f32>, b: vec2<f32>, e: f32) -> bool {
    if (e > 0.0) { return true; }
    if (e < 0.0) { return false; }
    // Deterministic top-left tie-breaker prevents seams and double-blending on shared edges.
    return (a.y < b.y) || (a.y == b.y && a.x < b.x);
}

@fragment
fn fs_main(in: PrismVsOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(u_terrain_depth));
    let tc = clamp(vec2<i32>(floor(in.pos.xy)), vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    let depth = textureLoad(u_terrain_depth, tc, 0);
    let uv_scr = (vec2<f32>(tc) + 0.5) / vec2<f32>(dims);
    let clip = vec4<f32>(uv_scr.x * 2.0 - 1.0, 1.0 - uv_scr.y * 2.0, depth, 1.0);
    let rel = u.inv_vp * clip;
    let v_world = rel.xyz / max(abs(rel.w), 1e-6) * sign(rel.w) + u.cam_cell.xyz;

    let p0 = in.v_p01.xy;
    let p1 = in.v_p01.zw;
    let p2 = in.v_p2_y.xy;
    let w_xz = v_world.xz;
    let e0 = (p2.x - p1.x) * (w_xz.y - p1.y) - (p2.y - p1.y) * (w_xz.x - p1.x);
    let e1 = (p0.x - p2.x) * (w_xz.y - p2.y) - (p0.y - p2.y) * (w_xz.x - p2.x);
    let e2 = (p1.x - p0.x) * (w_xz.y - p0.y) - (p1.y - p0.y) * (w_xz.x - p0.x);
    let area = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
    let sgn = select(-1.0, 1.0, area >= 0.0);
    let inv_area = 1.0 / select(area, 1.0, abs(area) < 1e-8);
    let b0 = e0 * inv_area;
    let b1 = e1 * inv_area;
    let b2 = e2 * inv_area;

    let v_uv = in.v_uv01.xy * b0 + in.v_uv01.zw * b1 + in.v_uv2_0.xy * b2;
    let v_uv2 = in.v_uv2_0.zw * b0 + in.v_uv2_12.xy * b1 + in.v_uv2_12.zw * b2;

    // Compute screen-space derivatives BEFORE any discard so mipmaps and normal tangents stay seamless.
    let dp1 = dpdx(v_world);
    let dp2 = dpdy(v_world);
    let uv0 = UV(0, v_uv, v_uv2);
    let uv0_dx = dpdx(uv0);
    let uv0_dy = dpdy(uv0);
    let uv1 = UV(1, v_uv, v_uv2);
    let uv1_dx = dpdx(uv1);
    let uv1_dy = dpdy(uv1);
    let uv2_m = UV(2, v_uv, v_uv2);
    let uv2_dx = dpdx(uv2_m);
    let uv2_dy = dpdy(uv2_m);
    let uv3_m = UV(3, v_uv, v_uv2);
    let uv3_dx = dpdx(uv3_m);
    let uv3_dy = dpdy(uv3_m);
    let uv4_m = UV(4, v_uv, v_uv2);
    let uv4_dx = dpdx(uv4_m);
    let uv4_dy = dpdy(uv4_m);
    let uv5_m = UV(5, v_uv, v_uv2);
    let uv5_dx = dpdx(uv5_m);
    let uv5_dy = dpdy(uv5_m);
    let uv_raw_dx = dpdx(v_uv);
    let uv_raw_dy = dpdy(v_uv);

    let inside = abs(area) >= 1e-8
        && depth < 0.999999
        && edgePass(select(p2, p1, area >= 0.0), select(p1, p2, area >= 0.0), e0 * sgn)
        && edgePass(select(p0, p2, area >= 0.0), select(p2, p0, area >= 0.0), e1 * sgn)
        && edgePass(select(p1, p0, area >= 0.0), select(p0, p1, area >= 0.0), e2 * sgn);
    if (!inside) { discard; }

    let eye = u.eye_exp.xyz;
    let dist = distance(v_world, eye);
    let sun = u.sun_fog.xyz;
    let fog = u.sun_fog.w;
    let sun_col = u.sun_col_haze.xyz;
    let haze_dist = u.sun_col_haze.w;
    let amb = u.amb_haze.xyz;
    let haze_fog = u.amb_haze.w;
    let gnd = u.gnd_vw.xyz;
    let bidir = u.bidirect_vh.xyz;
    let mode = m.mode_tex.x;
    let textured = select(m.mode_tex.y, 0, d.flags.w != 0.0);

    let G = normalAt(w_xz);
    var N = G;
    let V = select(normalize(eye - v_world), vec3<f32>(0.0, 1.0, 0.0), u.flags.x != 0);
    var c = vec4<f32>(0.45, 0.45, 0.45, 1.0);
    var ao = 1.0;
    var shade_map = 1.0;
    var gloss = 32.0;
    var smoothness = 0.25;
    var spec = vec3<f32>(0.0);
    var kE = vec3<f32>(0.0);
    var kA = vec3<f32>(1.0);
    var kD = vec3<f32>(1.0);
    var kF = vec3<f32>(0.0);
    if (mode != 0) { kE = m.mc[0].xyz; kA = m.mc[1].xyz; kD = m.mc[2].xyz; kF = m.mc[3].xyz; }

    if (mode == 1) {
        c = Tgrad(u_tex, 0, uv0, uv0_dx, uv0_dy);
        if (c.a < 0.015) { discard; }
        let mc_t = Tgrad(u_m3, 3, uv3_m, uv3_dx, uv3_dy);
        var dt = Tgrad(u_m2, 2, uv2_m, uv2_dx, uv2_dy).rgb;
        if (m.xo[2].z > 1.5) { dt = lin(dt); }
        c = vec4<f32>(under_macro(lin(c.rgb), mc_t) * dt * 2.0, c.a);
        let as_t = Tgrad(u_m4, 4, uv4_m, uv4_dx, uv4_dy);
        ao = as_t.g;
        shade_map = as_t.b;
        let s_t = Tgrad(u_m5, 5, uv5_m, uv5_dx, uv5_dy);
        spec = m.mc[4].xyz * s_t.g;
        gloss = max(m.power_cut.x * s_t.b, 1.0);
        smoothness = s_t.b;
        N = bump(N, Tgrad(u_m1, 1, uv1, uv1_dx, uv1_dy).xyz * 2.0 - 1.0, dp1, dp2, uv1_dx, uv1_dy);
    } else if (textured != 0) {
        c = apply_swizzle(textureSampleGrad(u_tex, s_tex, v_uv, uv_raw_dx, uv_raw_dy), 0);
        if (c.a < 0.015) { discard; }
        c = vec4<f32>(lin(c.rgb), c.a);
    } else {
        c = vec4<f32>(lin(c.rgb), c.a);
    }

    let sh = select(1.0, sampleCsm(v_world, G, dist, 0.08, u.lights, u.csm_splits, u.csm_biases, u_shadow, s_shadow), u.flags.y != 0);
    let ndl = max(dot(N, sun), 0.0);
    let back = max(dot(N, -sun), 0.0);
    let hemi = amb * (0.52 + 0.48 * clamp(G.y, 0.0, 1.0)) + gnd * clamp(-G.y, 0.0, 1.0);
    var lit = c.rgb * (hemi * ao * kA + sun_col * (kD * ndl * sh * shade_map + bidir * back * 0.18 * (0.25 + 0.75 * sh) + kF * (0.06 + 0.94 * sh)) + kE);
    let strength = max(spec.r, max(spec.g, spec.b));
    if (strength > 0.0) {
        let H = normalize(V + sun);
        let focus = clamp((gloss + 2.0) / 16.0, 0.08, 4.0);
        lit += sun_col * spec * focus * pow(max(dot(N, H), 0.0), gloss) * sh * step(0.0, dot(N, sun));
        let f = m.top_f0.w + (1.0 - m.top_f0.w) * pow(1.0 - max(dot(N, V), 0.0), 5.0);
        let sm = clamp(smoothness, 0.0, 1.0);
        let env = environment(normalize(mix(reflect(-V, N), N, (1.0 - sm) * 0.6)), sun.y, u.flags.z, u_env_tex, s_env, u.fog_color.xyz);
        lit += env * mix(vec3<f32>(1.0), c.rgb * 2.0, 0.6) * min(f, 0.6) * min(strength, 1.0) * 0.4 * ao * (0.15 + 0.85 * sm * sm);
    }
    if (in.v_tint.a >= 0.99) {
        lit = mix(lit, lin(in.v_tint.rgb), 0.55);
    }
    let ff = select(fogFactor(v_world, dist, fog, haze_dist, haze_fog, u.water_deep_fog.w, u.foam_col_fog.w), 0.0, u.flags.x != 0);
    let fcol = fogColorDir(v_world, eye, sun, u.fog_color.xyz, u.fog_sun_color.xyz);
    let shown = mix(lit, fcol, ff);
    return vec4<f32>(shown, select(c.a, 1.0, in.v_tint.a >= 0.99));
}
"#
    )
}

pub(super) fn shadow_wgsl() -> String {
    format!(
        "{MESH_TYPES_WGSL}\n{}",
        r#"
@group(0) @binding(0) var<uniform> u: MeshFrameUniforms;
@group(0) @binding(1) var s_tex: sampler;

@group(1) @binding(0) var<uniform> m: MatUniforms;
@group(1) @binding(1) var u_tex: texture_2d<f32>;

@vertex
fn vs_main(in: MeshVsIn) -> MeshVsOut {
    let p = vec4<f32>(in.a_pos, 1.0);
    let v_world = vec3<f32>(dot(in.i_r0, p), dot(in.i_r1, p), dot(in.i_r2, p));
    var out: MeshVsOut;
    out.v_world = v_world;
    out.v_n = vec3<f32>(0.0, 1.0, 0.0);
    out.v_uv = in.a_uv;
    out.v_uv2 = in.a_uv2;
    out.v_round = vec3<f32>(0.0);
    out.v_tint = in.i_tint;
    out.v_flow = vec3<f32>(0.0);
    out.pos = u.vp * vec4<f32>(v_world - u.cam_cell.xyz, 1.0);
    return out;
}

fn pick_ch(v: vec4<f32>, s: u32) -> f32 {
    if (s == 0u) { return v.r; }
    if (s == 1u) { return v.g; }
    if (s == 2u) { return v.b; }
    if (s == 3u) { return v.a; }
    return 1.0;
}

@fragment
fn fs_main(in: MeshVsOut) {
    let uv_dx = dpdx(in.v_uv);
    let uv_dy = dpdy(in.v_uv);
    if (m.mode_tex.y != 0) {
        let dist = distance(in.v_world, u.eye_exp.xyz);
        let cut = mix(0.42, 0.1, clamp(dist / 350.0, 0.0, 1.0));
        let raw = textureSampleGrad(u_tex, s_tex, in.v_uv, uv_dx, uv_dy);
        var a = pick_ch(raw, m.swizzle[0].w);
        a = mix(a, 1.0 - a, m.inv[0].w);
        if (a < cut) { discard; }
    }
}
"#
    )
}

pub(super) fn impostor_wgsl() -> String {
    format!(
        "{FOG_WGSL}\n{}",
        r#"
struct ImpostorUniforms {
    vp: mat4x4<f32>,
    cam_fog: vec4<f32>,
    right_haze: vec4<f32>,
    eye_haze: vec4<f32>,
    sun_col_vol: vec4<f32>,
    amb_sea: vec4<f32>,
    gnd_exp: vec4<f32>,
    sun_dir: vec4<f32>,
    fog_color: vec4<f32>,
    fog_sun_color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: ImpostorUniforms;
@group(0) @binding(1) var s_tex: sampler;
@group(0) @binding(2) var u_tex: texture_2d_array<f32>;

struct VsIn {
    @location(0) a_pos: vec2<f32>,
    @location(1) i_pos: vec4<f32>,
    @location(2) i_fit: vec4<f32>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) v_uv: vec3<f32>,
    @location(1) v_world: vec3<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let s = in.i_pos.w;
    let a = in.a_pos - 0.5;
    let r = normalize(vec3<f32>(u.right_haze.x, 0.0, u.right_haze.z));
    let v_world = in.i_pos.xyz + r * (a.x * s + in.i_fit.x) + vec3<f32>(0.0, 1.0, 0.0) * (a.y * s + in.i_fit.y);
    var out: VsOut;
    out.v_world = v_world;
    out.v_uv = vec3<f32>(a.x + 0.5, 0.5 - a.y, in.i_fit.z);
    out.pos = u.vp * vec4<f32>(v_world - u.cam_fog.xyz, 1.0);
    return out;
}

fn lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(u_tex, s_tex, in.v_uv.xy, i32(round(in.v_uv.z)));
    if (c.a < 0.5) { discard; }
    let amb_lit = lin(c.rgb) * (u.amb_sea.xyz * 0.78 + u.gnd_exp.xyz * 0.25);
    let lit = amb_lit + lin(c.rgb) * u.sun_col_vol.xyz * 0.42;
    let dist = distance(in.v_world, u.eye_haze.xyz);
    let ff = fogFactor(in.v_world, dist, u.cam_fog.w, u.right_haze.w, u.eye_haze.w, u.sun_col_vol.w, u.amb_sea.w);
    let fcol = fogColorDir(in.v_world, u.eye_haze.xyz, u.sun_dir.xyz, u.fog_color.xyz, u.fog_sun_color.xyz);
    return vec4<f32>(mix(lit, fcol, ff), 0.2 * (1.0 - ff));
}
"#
    )
}

pub(super) const SKY_WGSL: &str = r#"
struct SkyUniforms {
    f_exp: vec4<f32>,
    r_time: vec4<f32>,
    u_stars: vec4<f32>,
    sun_overcast: vec4<f32>,
    t_flags: vec4<f32>,
    game: vec4<f32>,
    light_sky: vec4<f32>,
    light_sun: vec4<f32>,
    light_haze: vec4<f32>,
    order: array<vec4<u32>, 7>,
    inverted: array<vec4<f32>, 7>,
};

@group(0) @binding(0) var<uniform> u: SkyUniforms;
@group(0) @binding(1) var s_clamp: sampler;
@group(0) @binding(2) var s_repeat: sampler;
@group(0) @binding(3) var u_atmo_tex: texture_2d<f32>;
@group(0) @binding(4) var u_env_tex: texture_2d<f32>;
@group(0) @binding(5) var u_air: texture_2d<f32>;
@group(0) @binding(6) var u_far_a: texture_2d<f32>;
@group(0) @binding(7) var u_far_b: texture_2d<f32>;
@group(0) @binding(8) var u_cloud_a: texture_2d<f32>;
@group(0) @binding(9) var u_cloud_b: texture_2d<f32>;
@group(0) @binding(10) var u_hills_a: texture_2d<f32>;
@group(0) @binding(11) var u_hills_b: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 1.0, 1.0);
    out.ndc = vec2<f32>(x, y);
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    var h = (bitcast<u32>(i.x) * 0x8da6b343u) ^ (bitcast<u32>(i.y) * 0xd8163841u);
    h = h ^ (h >> 16u);
    h = h * 0x7feb352du;
    h = h ^ (h >> 15u);
    h = h * 0x846ca68bu;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), f.x),
        mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), f.x),
        f.y
    );
}

fn fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    let rot = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    for (var i = 0; i < 5; i = i + 1) {
        v += a * noise(p);
        p = rot * p * 2.03 + vec2<f32>(17.0, 9.0);
        a *= 0.5;
    }
    return v;
}

fn starLight(d: vec3<f32>) -> vec3<f32> {
    let sc = floor((d.xz / (d.y + 0.25)) * 180.0);
    let star = step(0.9945, hash(sc)) * (0.4 + 0.6 * hash(sc + vec2<f32>(41.3, 19.7)));
    return vec3<f32>(0.88, 0.92, 1.0) * star * 2.4 * smoothstep(0.02, 0.25, d.y);
}

fn channel(c: vec4<f32>, i: u32) -> f32 {
    if (i == 0u) { return c.r; }
    if (i == 1u) { return c.g; }
    if (i == 2u) { return c.b; }
    if (i == 3u) { return c.a; }
    return 1.0;
}

fn picture(tex: texture_2d<f32>, i: i32, uv: vec2<f32>) -> vec4<f32> {
    let half_texel = 0.5 / f32(textureDimensions(tex).y);
    let at = vec2<f32>(uv.x, clamp(uv.y, half_texel, 1.0 - half_texel));
    let c = textureSampleLevel(tex, s_repeat, at, 0.0);
    let o = u.order[i];
    let v = vec4<f32>(channel(c, o.x), channel(c, o.y), channel(c, o.z), channel(c, o.w));
    return mix(v, vec4<f32>(1.0) - v, u.inverted[i]);
}

// Linear HDR sky radiance calibrated so Hable Filmic Tonemapping reproduces DayZ's exact sky.
fn gameSky(d: vec3<f32>, sun: vec3<f32>, stars: f32) -> vec3<f32> {
    let height = degrees(asin(clamp(d.y, -1.0, 1.0)));
    let round = atan2(d.x, d.z) / 6.2831853;
    let v = 1.0 - height / 90.0 * 0.9938 - 0.0034;
    let air = picture(u_air, 0, vec2<f32>(round, v)).rgb;
    let far_uv = vec2<f32>(round - u.game.z, v);
    let high = mix(picture(u_far_a, 1, far_uv), picture(u_far_b, 2, far_uv), u.game.y);
    let cloud_uv = vec2<f32>(round - u.game.w, v);
    let cloud = mix(picture(u_cloud_a, 3, cloud_uv), picture(u_cloud_b, 4, cloud_uv), u.game.y);

    let sun_height = max(asin(clamp(sun.y, -1.0, 1.0)), radians(18.0));
    let flat_sun = normalize(sun.xz + vec2<f32>(1e-5, 0.0));
    let glow_at = vec3<f32>(flat_sun.x * cos(sun_height), sin(sun_height), flat_sun.y * cos(sun_height));
    let away = degrees(acos(clamp(dot(d, glow_at), -1.0, 1.0))) / 31.0;
    let light = mix(u.light_sky.xyz, u.light_sun.xyz, exp(-away * away));

    var c = mix(air, high.rgb, high.a) * light;
    c = mix(c, cloud.rgb * u.light_sky.xyz, cloud.a);

    // Horizon hills and haze.
    let hills_v = 1.0 - min(0.003 + (height + 0.38) * 0.0186, d.y + 0.0235 * (1.0 - height / 70.0));
    let hills_uv = vec2<f32>(round, hills_v);
    let hills = mix(picture(u_hills_a, 5, hills_uv), picture(u_hills_b, 6, hills_uv), u.game.y);
    c = mix(c, hills.rgb * u.light_sky.xyz, hills.a);
    c = mix(c, u.light_haze.xyz, 1.0 - smoothstep(0.0, 2.5, height));

    // Calibrated linear HDR radiance (~0.48 matches DayZ screenshots after Hable Filmic + sRGB).
    var hdr = max(c, vec3<f32>(0.0)) * 0.48;

    // Bright HDR sun disc + halo (> 1.0 so HDR Bloom naturally catches the sun).
    let off = degrees(acos(clamp(dot(d, sun), -1.0, 1.0)));
    let disc = 9.0 * exp(-off * off / 24.0) + 1.1 * exp(-off / 6.5);
    let open = u.light_sky.w * (1.0 - 0.78 * cloud.a) * smoothstep(-0.03, 0.03, sun.y);
    hdr += normalize(u.light_sun.xyz + vec3<f32>(1e-4)) * disc * open;

    let night = 1.0 - smoothstep(-0.2, -0.05, sun.y);
    if (stars > 0.001 && night > 0.01 && d.y > 0.02) {
        hdr += starLight(d) * stars * night * (1.0 - cloud.a) * (1.0 - high.a);
    }
    return hdr;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let sun = u.sun_overcast.xyz;
    let overcast = u.sun_overcast.w;
    let time = u.r_time.w;
    let stars = u.u_stars.w;
    let d = normalize(u.f_exp.xyz + u.r_time.xyz * in.ndc.x * u.t_flags.x + u.u_stars.xyz * in.ndc.y * u.t_flags.y);
    // Alpha = 0.0 marks sky pixels so HBAO+ never darkens the sky.
    if (u.game.x != 0.0) {
        return vec4<f32>(gameSky(d, sun, stars), 0.0);
    }
    let h = clamp(d.y, -0.05, 1.0);
    var c = mix(vec3<f32>(0.46, 0.56, 0.68), vec3<f32>(0.12, 0.24, 0.52), pow(max(h, 0.0), 0.55));
    let day = smoothstep(-0.12, 0.3, sun.y);
    let auv = vec2<f32>(atan2(d.x, d.z) / 6.2831853 + 0.5, 1.0 - clamp(asin(clamp(d.y, 0.0, 1.0)) / 1.5707963, 0.0, 1.0));
    let euv = vec2<f32>(atan2(d.x, d.z) / 6.2831853 + 0.5, 0.5 - asin(clamp(d.y, -1.0, 1.0)) / 3.14159265);
    let atmo = pow(max(textureSampleLevel(u_atmo_tex, s_clamp, auv, 0.0).rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
    let env = pow(max(textureSampleLevel(u_env_tex, s_repeat, euv, 0.0).rgb, vec3<f32>(0.0)), vec3<f32>(2.2));
    if (u.t_flags.z != 0.0 && d.y >= -0.05) {
        c = mix(c, atmo, 0.72 * smoothstep(-0.05, 0.15, d.y));
    } else if (u.t_flags.w != 0.0 && d.y >= -0.05) {
        c = mix(c, env, 0.55);
    }
    c = mix(vec3<f32>(0.015, 0.02, 0.045), c, day);
    c = mix(c, vec3<f32>(0.85, 0.34, 0.14), (1.0 - smoothstep(0.0, 0.45, sun.y)) * smoothstep(0.35, 0.0, abs(h)) * 0.55 * smoothstep(-0.1, 0.05, sun.y));
    var cloud_mask = 0.0;
    if (d.y > 0.0) {
        let q = d.xz / (d.y + 0.12) * 0.9 + vec2<f32>(time * 0.004, time * 0.0015);
        let thr = mix(0.42, 0.18, clamp(overcast, 0.0, 1.0));
        let cover = smoothstep(thr, thr + 0.36, fbm(q * vec2<f32>(1.0, 2.2)) * 0.75 + fbm(q * 3.1) * 0.25);
        let cloud = mix(vec3<f32>(0.34, 0.39, 0.46), vec3<f32>(0.88, 0.90, 0.92), day) * (0.75 + 0.25 * max(sun.y, 0.0));
        cloud_mask = cover * mix(0.7, 0.92, clamp(overcast, 0.0, 1.0)) * smoothstep(0.0, 0.22, d.y);
        c = mix(c, cloud, cloud_mask);
    }
    let night = 1.0 - smoothstep(-0.14, 0.06, sun.y);
    if (stars > 0.001 && night > 0.01 && d.y > 0.02) {
        c += starLight(d) * stars * night * (1.0 - cloud_mask);
    }
    let s = max(dot(d, sun), 0.0);
    c += vec3<f32>(1.0, 0.85, 0.65) * (pow(s, 400.0) * 5.0 + pow(s, 12.0) * 0.14) * (1.0 - cloud_mask * 0.85);
    return vec4<f32>(c, 0.0);
}
"#;

/// Horizon-based Ambient Occlusion tuned to DayZ's `hbao_high.emat` (`NdotVBias = 0.35`,
/// dual small-scale + large-scale occlusion, smooth distance falloff).
pub(super) const AO_WGSL: &str = r#"
struct AoUniforms {
    inv: mat4x4<f32>,
    proj: mat4x4<f32>,
    texel_ao: vec4<f32>,
    look: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: AoUniforms;
@group(0) @binding(1) var u_depth: texture_depth_2d;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn texelAt(uv: vec2<f32>) -> vec2<i32> {
    return vec2<i32>(floor(uv * vec2<f32>(textureDimensions(u_depth))));
}

fn posOf(texel: vec2<i32>) -> vec3<f32> {
    let dims = vec2<i32>(textureDimensions(u_depth));
    let tc = clamp(texel, vec2<i32>(0, 0), dims - vec2<i32>(1, 1));
    let uv = (vec2<f32>(tc) + 0.5) / vec2<f32>(dims);
    let p = u.inv * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, textureLoad(u_depth, tc, 0), 1.0);
    return p.xyz / p.w;
}

const TURN: array<f32, 16> = array<f32, 16>(
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0,
    3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0
);

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let here = texelAt(in.uv - 0.25 * u.texel_ao.xy);
    if (textureLoad(u_depth, here, 0) >= 1.0) {
        return vec4<f32>(0.0, 1.0e4, 0.0, 1.0);
    }
    let p = posOf(here);
    let dist = length(p);
    let fade = 1.0 - smoothstep(120.0, 220.0, dist);
    if (fade <= 0.0) {
        return vec4<f32>(0.0, dist, 0.0, 1.0);
    }
    let px = posOf(here + vec2<i32>(1, 0)) - p;
    let nx = p - posOf(here - vec2<i32>(1, 0));
    let py = posOf(here + vec2<i32>(0, 1)) - p;
    let ny = p - posOf(here - vec2<i32>(0, 1));
    let dx = select(nx, px, dot(px, px) < dot(nx, nx));
    let dy = select(ny, py, dot(py, py) < dot(ny, ny));
    var n = normalize(cross(dx, dy));
    if (dot(n, p) > 0.0) { n = -n; }
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.y) < 0.9);
    let t = normalize(cross(n, up));
    let b = cross(n, t);
    let radius = u.look.x * clamp(dist * 0.06, 0.28, 1.8);
    let cell = vec2<i32>(in.pos.xy) & vec2<i32>(3, 3);
    let step16 = TURN[cell.y * 4 + cell.x];
    let turn = (step16 + 0.5) * (6.2832 / 16.0);
    let shift = fract(step16 * 0.618034);
    let ao_n = max(i32(u.texel_ao.z), 1);
    // DayZ `hbao_high.emat`: NdotVBias = 0.35, SmallScaleAO = 1.3.
    let ndotv_bias = 0.28;
    var occ = 0.0;
    for (var i = 0; i < ao_n; i = i + 1) {
        let k = (f32(i) + shift) / f32(ao_n);
        let a = turn + f32(i) * 2.39996;
        let dir = (t * cos(a) + b * sin(a)) * sqrt(k) + n * sqrt(1.0 - k * 0.85);
        let s = p + dir * radius * mix(0.20, 1.0, k);
        let q = u.proj * vec4<f32>(s, 1.0);
        let q_ndc = q.xy / q.w;
        let suv = vec2<f32>(q_ndc.x * 0.5 + 0.5, 0.5 - q_ndc.y * 0.5);
        if (q.w <= 0.0 || suv.x < 0.0 || suv.y < 0.0 || suv.x > 1.0 || suv.y > 1.0) { continue; }
        let w = posOf(texelAt(suv)) - p;
        let l = length(w);
        if (l < 1e-3) { continue; }
        let sin_h = clamp((dot(w, n) / l - ndotv_bias) / (1.0 - ndotv_bias), 0.0, 1.0);
        let falloff = 1.0 - smoothstep(radius * 0.6, radius * 2.2, l);
        let small_boost = mix(1.3, 1.0, smoothstep(0.0, radius * 0.4, l));
        occ += sin_h * falloff * small_boost;
    }
    let shut = min(1.55 * occ / f32(ao_n), 1.0);
    return vec4<f32>(fade * u.look.y * (1.0 - pow(1.0 - shut, u.look.z)), dist, 0.0, 1.0);
}
"#;

/// HDR Bloom prefilter + Karis downsample (`glow.emat`: Threshold = 0.5, Steepness = 1.25).
pub(super) const BLOOM_PRE_WGSL: &str = r#"
struct BloomUniforms {
    texel_thresh: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: BloomUniforms;
@group(0) @binding(1) var s_linear: sampler;
@group(0) @binding(2) var u_src: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn karis(c: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + luma(max(c, vec3<f32>(0.0))));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let o = u.texel_thresh.xy * 0.5;
    let a = max(textureSampleLevel(u_src, s_linear, in.uv + vec2<f32>(-o.x, -o.y), 0.0).rgb, vec3<f32>(0.0));
    let b = max(textureSampleLevel(u_src, s_linear, in.uv + vec2<f32>( o.x, -o.y), 0.0).rgb, vec3<f32>(0.0));
    let c = max(textureSampleLevel(u_src, s_linear, in.uv + vec2<f32>(-o.x,  o.y), 0.0).rgb, vec3<f32>(0.0));
    let d = max(textureSampleLevel(u_src, s_linear, in.uv + vec2<f32>( o.x,  o.y), 0.0).rgb, vec3<f32>(0.0));
    let wa = karis(a); let wb = karis(b); let wc = karis(c); let wd = karis(d);
    let col = (a * wa + b * wb + c * wc + d * wd) / max(wa + wb + wc + wd, 1e-4);
    let br = max(col.r, max(col.g, col.b));
    let thresh = u.texel_thresh.z;
    let knee = thresh * 0.45;
    let soft = clamp(br - thresh + knee, 0.0, 2.0 * knee);
    let contrib = max(br - thresh, (soft * soft) / max(4.0 * knee, 1e-4));
    let scale = (contrib / max(br, 1e-4)) * pow(clamp(br / max(thresh, 1e-4), 0.0, 4.0), max(u.texel_thresh.w - 1.0, 0.0) * 0.5);
    return vec4<f32>(min(col * scale, vec3<f32>(6.0)), 1.0);
}
"#;

/// 13-tap energy-preserving Bloom downsample.
pub(super) const BLOOM_DOWN_WGSL: &str = r#"
struct BloomUniforms {
    texel_thresh: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: BloomUniforms;
@group(0) @binding(1) var s_linear: sampler;
@group(0) @binding(2) var u_src: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let x = u.texel_thresh.x;
    let y = u.texel_thresh.y;
    let uv = in.uv;
    let a = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-2.0 * x,  2.0 * y), 0.0).rgb;
    let b = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( 0.0,      2.0 * y), 0.0).rgb;
    let c = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( 2.0 * x,  2.0 * y), 0.0).rgb;
    let d = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-2.0 * x,  0.0    ), 0.0).rgb;
    let e = textureSampleLevel(u_src, s_linear, uv,                                 0.0).rgb;
    let f = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( 2.0 * x,  0.0    ), 0.0).rgb;
    let g = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-2.0 * x, -2.0 * y), 0.0).rgb;
    let h = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( 0.0,     -2.0 * y), 0.0).rgb;
    let i = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( 2.0 * x, -2.0 * y), 0.0).rgb;
    let j = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-x,  y), 0.0).rgb;
    let k = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( x,  y), 0.0).rgb;
    let l = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-x, -y), 0.0).rgb;
    let m = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( x, -y), 0.0).rgb;
    var col = e * 0.125;
    col += (a + c + g + i) * 0.03125;
    col += (b + d + f + h) * 0.0625;
    col += (j + k + l + m) * 0.125;
    return vec4<f32>(max(col, vec3<f32>(0.0)), 1.0);
}
"#;

/// 9-tap tent filter Bloom upsample (additively blended onto the next finer mip).
pub(super) const BLOOM_UP_WGSL: &str = r#"
struct BloomUniforms {
    texel_thresh: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: BloomUniforms;
@group(0) @binding(1) var s_linear: sampler;
@group(0) @binding(2) var u_src: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let r = u.params.x;
    let x = u.texel_thresh.x * r;
    let y = u.texel_thresh.y * r;
    let uv = in.uv;
    let a = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-x,  y), 0.0).rgb;
    let b = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(0.0, y), 0.0).rgb;
    let c = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( x,  y), 0.0).rgb;
    let d = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-x, 0.0), 0.0).rgb;
    let e = textureSampleLevel(u_src, s_linear, uv,                      0.0).rgb;
    let f = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( x, 0.0), 0.0).rgb;
    let g = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(-x, -y), 0.0).rgb;
    let h = textureSampleLevel(u_src, s_linear, uv + vec2<f32>(0.0,-y), 0.0).rgb;
    let i = textureSampleLevel(u_src, s_linear, uv + vec2<f32>( x, -y), 0.0).rgb;
    let col = (e * 4.0 + (b + d + f + h) * 2.0 + (a + c + g + i)) * (1.0 / 16.0);
    return vec4<f32>(max(col, vec3<f32>(0.0)), 1.0);
}
"#;

/// Screen-space sun shafts matching DayZ's `godrayssun.emat` (`Intensity 0.8`,
/// `OverBurnIntensity 0.25`, `OverBurnStart 0.025`, `OverBurnEnd 0.175`).
pub(super) const GODRAYS_WGSL: &str = r#"
struct GodRaysUniforms {
    sun_screen: vec4<f32>,
    sun_color_aspect: vec4<f32>,
    overburn: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: GodRaysUniforms;
@group(0) @binding(1) var u_depth: texture_depth_2d;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (u.overburn.z < 0.5) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let sun_uv = u.sun_screen.xy;
    let aspect = u.sun_color_aspect.w;
    let to_sun = sun_uv - in.uv;
    let dist = length(vec2<f32>(to_sun.x * aspect, to_sun.y));
    if (dist > 1.15) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let dims = vec2<i32>(textureDimensions(u_depth));
    let STEPS: i32 = 32;
    let delta = to_sun * (0.92 / f32(STEPS));
    // Jimenez Interleaved Gradient Noise: zero horizontal/vertical periodicity, breaks banding cleanly.
    let dither = fract(52.9829189 * fract(dot(in.pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    var p = in.uv + delta * dither;
    var accum = 0.0;
    var weight = 1.0;
    let decay = 0.945;
    for (var i = 0; i < STEPS; i = i + 1) {
        if (p.x >= 0.0 && p.x <= 1.0 && p.y >= 0.0 && p.y <= 1.0) {
            let tc = clamp(vec2<i32>(p * vec2<f32>(dims)), vec2<i32>(0), dims - vec2<i32>(1));
            let d = textureLoad(u_depth, tc, 0);
            let sky = step(0.9999, d);
            let sd = length(vec2<f32>((p.x - sun_uv.x) * aspect, p.y - sun_uv.y));
            let mask = 1.0 - smoothstep(u.overburn.x, u.overburn.y * 2.2, sd);
            accum += sky * mask * weight;
        }
        p += delta;
        weight *= decay;
    }
    let radial = 1.0 - smoothstep(0.05, 1.05, dist);
    let shafts = (accum / f32(STEPS)) * u.sun_screen.z * radial * 2.2;
    let overburn = (1.0 - smoothstep(u.overburn.x, u.overburn.y, dist)) * u.sun_screen.w * step(0.9999, textureLoad(u_depth, clamp(vec2<i32>(in.uv * vec2<f32>(dims)), vec2<i32>(0), dims - vec2<i32>(1)), 0));
    return vec4<f32>(u.sun_color_aspect.xyz * (shafts + overburn * 0.35), 1.0);
}
"#;

/// Pass A of GPU Auto-Exposure: 16×16 center-weighted log-luminance reduction.
pub(super) const LUM_DOWN_WGSL: &str = r#"
@group(0) @binding(0) var s_linear: sampler;
@group(0) @binding(1) var u_color: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let cell = 1.0 / 16.0;
    var sum = 0.0;
    for (var j = 0; j < 4; j = j + 1) {
        for (var i = 0; i < 4; i = i + 1) {
            let off = (vec2<f32>(f32(i), f32(j)) + 0.5) * 0.25 - 0.5;
            let uv = clamp(in.uv + off * cell, vec2<f32>(0.001), vec2<f32>(0.999));
            let c = max(textureSampleLevel(u_color, s_linear, uv, 0.0).rgb, vec3<f32>(0.0));
            let lum = clamp(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.002, 8.0);
            sum += log2(lum);
        }
    }
    return vec4<f32>(sum * (1.0 / 16.0), 0.0, 0.0, 1.0);
}
"#;

/// Pass B of GPU Auto-Exposure: 1×1 smooth eye adaptation (`SpeedDarkToBright = 6`, `EVMin`/`EVMax`).
pub(super) const EXPOSURE_ADAPT_WGSL: &str = r#"
struct ExposureUniforms {
    params: vec4<f32>,
    params2: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: ExposureUniforms;
@group(0) @binding(1) var u_lum16: texture_2d<f32>;
@group(0) @binding(2) var u_prev: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    if (u.params2.x < 0.5) {
        return vec4<f32>(1.0, 0.0, 0.0, 1.0);
    }
    var sum = 0.0;
    var wsum = 0.0;
    for (var y = 0; y < 16; y = y + 1) {
        for (var x = 0; x < 16; x = x + 1) {
            // Center-weighted metering (95% VisiblePercent bias away from extreme corners).
            let dx = (f32(x) + 0.5) / 16.0 - 0.5;
            let dy = (f32(y) + 0.5) / 16.0 - 0.5;
            let w = 1.0 - 0.55 * clamp(dx * dx + dy * dy, 0.0, 0.5);
            sum += textureLoad(u_lum16, vec2<i32>(x, y), 0).r * w;
            wsum += w;
        }
    }
    let avg_lum = exp2(sum / max(wsum, 1e-4));
    // Calibrate target key against DayZ's Filmic exposure bias (4.0) & white point (1.5):
    // outdoor scenes average ~0.13-0.18 linear at baseline exposure 1.0.
    let desired = max(u.params.x * 0.62, 0.02);
    // Respect DayZ's lighting table EVMin/EVMax bounds (at clear noon EVMax = 0.2 prevents sky blowout).
    let ev_lo = clamp(u.params.y, -1.2, 0.0);
    let ev_hi = clamp(u.params.z, 0.15, 0.85);
    let raw_ev = clamp(log2(desired / max(avg_lum, 1e-4)), ev_lo, ev_hi);
    let goal = exp2(raw_ev);
    let prev = max(textureLoad(u_prev, vec2<i32>(0, 0), 0).r, 0.05);
    let dt = clamp(u.params.w, 0.0, 0.25);
    let speed = select(u.params2.z, u.params2.y, goal > prev);
    let adapted = select(prev + (goal - prev) * (1.0 - exp(-dt * speed)), goal, u.params2.w > 0.5);
    return vec4<f32>(clamp(adapted, 0.2, 3.0), 0.0, 0.0, 1.0);
}
"#;

/// Final HDR Composite: Ambient-Only HBAO+ → GodRays → Bloom → Exposure → DayZ Hable Filmic Tonemapping → sRGB → FXAA.
pub(super) const POST_WGSL: &str = r#"
struct PostUniforms {
    texels: vec4<f32>,
    params: vec4<f32>,
    tone_params: vec4<f32>,
    filmic_abcd: vec4<f32>,
    filmic_efbw: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: PostUniforms;
@group(0) @binding(1) var s_linear: sampler;
@group(0) @binding(2) var s_nearest: sampler;
@group(0) @binding(3) var u_color: texture_2d<f32>;
@group(0) @binding(4) var u_occl: texture_2d<f32>;
@group(0) @binding(5) var u_bloom: texture_2d<f32>;
@group(0) @binding(6) var u_godrays: texture_2d<f32>;
@group(0) @binding(7) var u_exposure: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn hable(x: vec3<f32>) -> vec3<f32> {
    let A = u.filmic_abcd.x;
    let B = u.filmic_abcd.y;
    let C = u.filmic_abcd.z;
    let D = u.filmic_abcd.w;
    let E = u.filmic_efbw.x;
    let F = u.filmic_efbw.y;
    return ((x * (A * x + C * B) + D * E) / (x * (A * x + B) + D * F)) - E / F;
}

fn tonemapToSrgb(hdr: vec3<f32>, exp_mul: f32) -> vec3<f32> {
    let c = max(hdr, vec3<f32>(0.0));
    if (u.tone_params.w < 0.5) {
        // Diagnostic modes (Mask, Height, Slope, Flow, Density, Satellite): exact sRGB passthrough.
        return pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
    }
    let exposed = c * exp_mul;
    if (u.tone_params.y > 0.5) {
        let bias = u.filmic_efbw.z;
        let wp = u.filmic_efbw.w;
        let w = max(hable(vec3<f32>(wp * bias)), vec3<f32>(1e-5));
        let mapped = clamp(hable(exposed * bias) / w, vec3<f32>(0.0), vec3<f32>(1.0));
        return pow(mapped, vec3<f32>(1.0 / 2.2));
    }
    // Legacy soft-shoulder tonemapper when DayZ Game Lighting is disabled.
    let srgb = pow(exposed, vec3<f32>(1.0 / 2.2));
    let over = max(srgb - vec3<f32>(0.7), vec3<f32>(0.0));
    return min(srgb, vec3<f32>(0.7)) + 0.3 * (vec3<f32>(1.0) - exp(-over / 0.3));
}

fn sampleAo(uv: vec2<f32>, otexel: vec2<f32>) -> f32 {
    let c = textureSampleLevel(u_occl, s_nearest, uv, 0.0).rg;
    if (c.g >= 1.0e3) { return 0.0; }
    let tol = 0.04 * c.g + 0.05;
    var sum = 0.0;
    var weight = 0.0;
    for (var y = -2; y < 2; y = y + 1) {
        for (var x = -2; x < 2; x = x + 1) {
            let s = textureSampleLevel(u_occl, s_nearest, uv + vec2<f32>(f32(x), f32(y)) * otexel, 0.0).rg;
            let w = max(1.0 - abs(s.g - c.g) / tol, 0.0);
            sum += s.r * w;
            weight += w;
        }
    }
    return sum / max(weight, 1e-3);
}

fn sampleGodRaysSmooth(uv: vec2<f32>) -> vec3<f32> {
    let g_texel = 1.0 / max(vec2<f32>(textureDimensions(u_godrays)), vec2<f32>(1.0));
    let o = g_texel * 0.65;
    return 0.25 * (
        textureSampleLevel(u_godrays, s_linear, uv + vec2<f32>(-o.x, -o.y), 0.0).rgb +
        textureSampleLevel(u_godrays, s_linear, uv + vec2<f32>( o.x, -o.y), 0.0).rgb +
        textureSampleLevel(u_godrays, s_linear, uv + vec2<f32>(-o.x,  o.y), 0.0).rgb +
        textureSampleLevel(u_godrays, s_linear, uv + vec2<f32>( o.x,  o.y), 0.0).rgb
    );
}

fn shadeColor(uv: vec2<f32>, exp_mul: f32, ao_val: f32, add_fx: vec3<f32>) -> vec3<f32> {
    let raw = textureSampleLevel(u_color, s_linear, uv, 0.0);
    var col = raw.rgb;
    if (u.tone_params.w > 0.5) {
        // HBAO+: full strength in ambient/shadow, plus 50% contact occlusion in direct sunlight
        // so sunlit corners, wall bases, and curbs stay grounded (sky keeps raw.a == 0.0).
        if (u.params.x > 0.5) {
            let occ = clamp(raw.a, 0.0, 1.0);
            let ao_mask = select(0.0, mix(0.50, 1.0, occ), occ > 0.001);
            col *= 1.0 - ao_val * ao_mask;
        }
        col += add_fx;
    }
    return tonemapToSrgb(col, exp_mul);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

// Fast perceptual luma for FXAA edge detection (1 texture fetch, no bloom/godrays/pow3).
fn fastNeighborLuma(uv: vec2<f32>, exp_mul: f32, ao_val: f32, fx_luma: f32) -> f32 {
    let raw = textureSampleLevel(u_color, s_linear, uv, 0.0);
    var y = max(dot(raw.rgb, vec3<f32>(0.299, 0.587, 0.114)), 0.0);
    if (u.tone_params.w > 0.5) {
        if (u.params.x > 0.5) {
            let occ = clamp(raw.a, 0.0, 1.0);
            let ao_mask = select(0.0, mix(0.50, 1.0, occ), occ > 0.001);
            y *= 1.0 - ao_val * ao_mask;
        }
        y = (y + fx_luma) * exp_mul;
        // Fast monotonic approximation of Filmic + gamma 1/2.2 for edge contrast.
        return sqrt(clamp((y * 1.35) / (1.0 + y * 1.15), 0.0, 1.0));
    }
    return sqrt(clamp(y, 0.0, 1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let texel = u.texels.xy;
    let otexel = u.texels.zw;
    let auto_exp = select(1.0, max(textureLoad(u_exposure, vec2<i32>(0, 0), 0).r, 0.2), u.tone_params.z > 0.5);
    let exp_mul = u.tone_params.x * auto_exp;
    let ao_val = select(0.0, sampleAo(uv, otexel), u.params.x > 0.5 && u.tone_params.w > 0.5);
    // Bloom and GodRays are soft low-frequency buffers: sample once per pixel, never 9x in FXAA.
    var add_fx = vec3<f32>(0.0);
    if (u.tone_params.w > 0.5) {
        if (u.params.w > 0.5) {
            add_fx += sampleGodRaysSmooth(uv);
        }
        if (u.params.z > 0.001) {
            add_fx += textureSampleLevel(u_bloom, s_linear, uv, 0.0).rgb * u.params.z;
        }
    }
    let m = shadeColor(uv, exp_mul, ao_val, add_fx);
    if (u.params.y < 0.5) {
        return vec4<f32>(m, 1.0);
    }
    let fx_luma = dot(add_fx, vec3<f32>(0.299, 0.587, 0.114));
    let lnw = fastNeighborLuma(uv + vec2<f32>(-1.0, -1.0) * texel, exp_mul, ao_val, fx_luma);
    let lne = fastNeighborLuma(uv + vec2<f32>( 1.0, -1.0) * texel, exp_mul, ao_val, fx_luma);
    let lsw = fastNeighborLuma(uv + vec2<f32>(-1.0,  1.0) * texel, exp_mul, ao_val, fx_luma);
    let lse = fastNeighborLuma(uv + vec2<f32>( 1.0,  1.0) * texel, exp_mul, ao_val, fx_luma);
    let lm = luma(m);
    let lo = min(lm, min(min(lnw, lne), min(lsw, lse)));
    let hi = max(lm, max(max(lnw, lne), max(lsw, lse)));
    if (hi - lo < max(0.03, hi * 0.125)) {
        return vec4<f32>(m, 1.0);
    }
    var dir = vec2<f32>(-((lnw + lne) - (lsw + lse)), (lnw + lsw) - (lne + lse));
    let reduce = max((lnw + lne + lsw + lse) * 0.03125, 0.0078125);
    dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + reduce), vec2<f32>(-8.0), vec2<f32>(8.0)) * texel;
    let a = 0.5 * (
        shadeColor(uv + dir * (1.0 / 3.0 - 0.5), exp_mul, ao_val, add_fx) +
        shadeColor(uv + dir * (2.0 / 3.0 - 0.5), exp_mul, ao_val, add_fx)
    );
    let b = a * 0.5 + 0.25 * (
        shadeColor(uv - dir * 0.5, exp_mul, ao_val, add_fx) +
        shadeColor(uv + dir * 0.5, exp_mul, ao_val, add_fx)
    );
    let lb = luma(b);
    return vec4<f32>(select(b, a, lb < lo || lb > hi), 1.0);
}
"#;
