//! WGSL shaders and Pod-aligned uniform structs for the WGPU renderer.
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct TerrainUniforms {
    pub vp: [f32; 16],
    pub light: [f32; 16],
    /// xyz = cam, w = cell
    pub cam_cell: [f32; 4],
    /// xyz = eye, w = world
    pub eye_world: [f32; 4],
    /// xyz = sun, w = fog
    pub sun_fog: [f32; 4],
    /// xyz = sun_col, w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb, w = haze_fog
    pub amb_haze: [f32; 4],
    /// xy = size, zw = mask_size
    pub size_mask: [f32; 4],
    pub detail_rect: [f32; 4],
    pub brush: [f32; 4],
    pub brush_color: [f32; 4],
    pub grid: [f32; 4],
    /// x = height_min, y = height_max, z = sea, w = tide
    pub height_sea: [f32; 4],
    /// x = waves, y = time, z = exposure, w = bias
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
    /// xyz = colour far things fade into
    pub fog_color: [f32; 4],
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
    /// xyz = sun_col, w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb, w = haze_fog
    pub amb_haze: [f32; 4],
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
    /// xyz = colour far things fade into
    pub fog_color: [f32; 4],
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
    /// xyz = sun_col, w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb, w = haze_fog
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
    /// xyz = colour far things fade into
    pub fog_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MeshFrameUniforms {
    pub vp: [f32; 16],
    pub light: [f32; 16],
    /// xyz = cam, w = cell
    pub cam_cell: [f32; 4],
    /// xyz = eye, w = exposure
    pub eye_exp: [f32; 4],
    /// xyz = sun, w = fog
    pub sun_fog: [f32; 4],
    /// xyz = sun_col, w = haze_dist
    pub sun_col_haze: [f32; 4],
    /// xyz = amb, w = haze_fog
    pub amb_haze: [f32; 4],
    /// xyz = water_deep, w = vol_fog_offset
    pub water_deep_fog: [f32; 4],
    /// xyz = foam_color, w = fog_sea
    pub foam_col_fog: [f32; 4],
    /// xy = size, z = time, w = bias
    pub size_time_bias: [f32; 4],
    /// x = wave_amp, y = wave_freq, z = wave_persist, w = water_sun_pow
    pub wave0: [f32; 4],
    /// x = water_sun_inf, y = water_grey, z = overcast, w = 0
    pub wave1: [f32; 4],
    /// x = ortho, y = has_shadow, z = has_env, w = wave_octaves
    pub flags: [i32; 4],
    /// xyz = colour far things fade into
    pub fog_color: [f32; 4],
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
    /// x = mode, y = textured, z = unused, w = unused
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
    /// xyz = sun_col, w = vol_fog_offset
    pub sun_col_vol: [f32; 4],
    /// xyz = amb, w = fog_sea
    pub amb_sea: [f32; 4],
    /// x = exposure, yzw = 0
    pub exposure: [f32; 4],
    /// xyz = colour far things fade into
    pub fog_color: [f32; 4],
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
pub(super) struct PostUniforms {
    /// xy = texel, zw = otexel
    pub texels: [f32; 4],
    /// x = ao (0/1), y = fxaa (0/1), z = share of the occlusion leaves and grass take, w = unused
    pub params: [f32; 4],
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
"#;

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
    return mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y);
}
"#;

const WATER_WGSL: &str = r#"
fn environment(d: vec3<f32>, sun_y: f32, has_env: i32, env_tex: texture_2d<f32>, s_env: sampler, fog_color: vec3<f32>) -> vec3<f32> {
    let day = smoothstep(-0.12, 0.3, sun_y);
    let euv = vec2<f32>(atan2(d.x, d.z) / 6.2831853 + 0.5, 0.5 - asin(clamp(d.y, -1.0, 1.0)) / 3.14159265);
    let sampled_env = textureSampleLevel(env_tex, s_env, euv, 0.0).rgb * mix(0.16, 1.0, day);
    if (has_env != 0) {
        return sampled_env;
    }
    if (d.y < 0.0) {
        return mix(vec3<f32>(0.03, 0.04, 0.05), vec3<f32>(0.22, 0.24, 0.18), day);
    }
    let sky = fog_color * mix(vec3<f32>(1.0), vec3<f32>(0.52, 0.67, 0.86), pow(d.y, 0.55));
    return mix(vec3<f32>(0.09, 0.11, 0.2), sky, day);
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

// Slope of the waves at p: the game's picture of ripples laid in several sizes, the longest first,
// each drifting its own way. A frequency of 9 gives the tile of 11 m seen in the game.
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
        // Sharper than the pixel asks for: the glints far away come from ripples smaller than it.
        let k = 0.45 / tile;
        let n = textureSampleGrad(ripples, s_ripples, (m * p + drift) / tile + f32(i) * 0.37, m * dx * k, m * dy * k).rg * 2.0 - 0.996;
        // Back into the directions of the map.
        g += (n * m) * a;
        sum += a * a;
        a *= persist;
        tile *= 0.3125;
    }
    return g / sqrt(sum) * strength * clamp(wave_amp / 0.081, 0.0, 4.0) * 0.6;
}

// The net of light the waves throw on a shallow bottom, 0 to 1: thin lines round cells of about
// a metre, which sway and change shape.
fn bottomLight(p: vec2<f32>, time: f32) -> f32 {
    let q = p * 1.05 + 0.35 * vec2<f32>(sin(p.y * 1.3 + time * 0.8), sin(p.x * 1.1 - time * 0.7));
    let a = abs(vnoise(q + vec2<f32>(time * 0.12, 0.0)) * 2.0 - 1.0);
    let b = abs(vnoise(vec2<f32>(q.y, -q.x) * 1.27 - vec2<f32>(0.0, time * 0.1) + 31.7) * 2.0 - 1.0);
    return max(1.0 - smoothstep(0.0, 0.2, a), 1.0 - smoothstep(0.0, 0.2, b));
}

// Water as the game shows it, measured in pictures of it at noon, under clouds and at sunset:
// looking down it has a set share of the light of the horizon, told by the colour of its material,
// and the flatter the view the more it mirrors the sky. It also fades into the haze far away.
fn shadeWater(
    wp: vec3<f32>, depth: f32, foam: f32, clear: f32, body: vec3<f32>, strength: f32, extra: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>,
    eye: vec3<f32>, ortho: bool, sun: vec3<f32>, sun_col: vec3<f32>, exposure: f32, time: f32,
    fog: f32, haze_dist: f32, haze_fog: f32, vol_fog_offset: f32, fog_sea: f32,
    wave_amp: f32, wave_freq: f32, wave_octaves: i32, wave_persist: f32,
    foam_color: vec3<f32>, water_sun_pow: f32, water_sun_inf: f32, water_grey: f32, overcast: f32,
    ripples: texture_2d<f32>, s_ripples: sampler, fog_color: vec4<f32>,
) -> vec4<f32> {
    let dist = select(distance(wp, eye), 0.0, ortho);
    let V = select(normalize(eye - wp), vec3<f32>(0.0, 1.0, 0.0), ortho);
    let g = waveSlope(wp.xz, dx, dy, strength, wave_amp, wave_freq, wave_octaves, wave_persist, time, ripples, s_ripples);
    // The glints of the sun come from steeper ripples than the mirror of the sky.
    let N = normalize(vec3<f32>(-g.x * 0.37 - extra.x, 1.0, -g.y * 0.37 - extra.y));
    let Ns = normalize(vec3<f32>(-g.x * 1.3 - extra.x, 1.0, -g.y * 1.3 - extra.y));
    let nv = clamp(dot(N, V), 0.0, 1.0);
    let f = 0.02 + 0.9 * pow(1.0 - nv, 3.0);
    // The plain sky has no light of its own time of day.
    let horizon = fog_color.xyz * select(mix(0.16, 1.0, smoothstep(-0.12, 0.3, sun.y)), 1.0, fog_color.w > 0.5);
    let dull = overcast * overcast;
    let above = horizon * mix(vec3<f32>(0.6, 0.76, 0.95), vec3<f32>(0.86), dull);
    let r = reflect(-V, N);
    let refl = mix(horizon, above, pow(clamp(abs(r.y), 0.0, 1.0), 0.55));
    var deep = horizon * (vec3<f32>(0.34, 0.34, 0.385) + body * 1.15) * (1.0 + 0.35 * dull);
    deep = mix(vec3<f32>(dot(deep, vec3<f32>(0.299, 0.587, 0.114))), deep, clamp(water_grey, 0.0, 1.0) * (1.0 - 0.7 * dull));
    let path = max(depth, 0.0) * (1.0 + 1.0 / max(V.y, 0.1));
    let T = exp(-path * 2.5 / max(clear, 0.1));
    let H = normalize(V + sun);
    let glint = pow(max(dot(Ns, H), 0.0), max(water_sun_pow, 4.0)) * water_sun_inf * (1.0 - 0.5 * dull) * step(0.0, sun.y) * select(1.0, 0.0, ortho);
    // As bright as the screen goes, in the colour of the sun.
    let spec = sun_col / max(max(sun_col.r, max(sun_col.g, sun_col.b)), 1e-3) * min(glint * max(sun_col.r, max(sun_col.g, sun_col.b)), 1.1);
    var c = deep * (1.0 - T) * (1.0 - f) + refl * f + spec;
    var a = max(1.0 - T * (1.0 - f), clamp(glint, 0.0, 1.0));
    if (T > 0.05 && strength > 0.0 && sun.y > 0.0 && !ortho) {
        let below = wp.xz - V.xz / max(V.y, 0.2) * depth * 0.75;
        let fade = (1.0 - smoothstep(25.0, 70.0, dist)) * smoothstep(0.05, 0.4, depth) * T * (1.0 - f) * (1.0 - dull);
        let net = bottomLight(below, time) * fade * 0.15;
        c += horizon * net;
        a = max(a, net);
    }
    let fc = clamp(foam_color * 3.6, vec3<f32>(0.0), vec3<f32>(1.0)) * horizon;
    c = mix(c, fc, foam);
    a = mix(a, 1.0, foam);
    let k = max(fogFactor(wp, dist, fog, haze_dist, haze_fog, vol_fog_offset, fog_sea), 1.0 - exp(-dist / 1300.0));
    c = mix(c, horizon * max(a, 1e-3), k);
    a = mix(a, 1.0, k);
    return vec4<f32>(c / max(a, 1e-3) * exposure, clamp(a, 0.0, 1.0));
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
    light: mat4x4<f32>,
    cam_cell: vec4<f32>,
    eye_world: vec4<f32>,
    sun_fog: vec4<f32>,
    sun_col_haze: vec4<f32>,
    amb_haze: vec4<f32>,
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
@group(1) @binding(8) var u_shadow: texture_depth_2d;
@group(1) @binding(9) var u_flow: texture_2d<f32>;
@group(1) @binding(10) var u_density: texture_2d<f32>;
@group(1) @binding(11) var u_loot: texture_2d<f32>;
@group(1) @binding(12) var u_mid_detail: texture_2d<f32>;
@group(1) @binding(13) var u_terrain_normal: texture_2d<f32>;
"#;

pub(super) fn terrain_wgsl() -> String {
    format!(
        "{TERRAIN_HEADER_WGSL}\n{HEIGHT_WGSL}\n{FOG_WGSL}\n{SEA_WGSL}\n{}",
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

fn tone(c: vec3<f32>) -> vec3<f32> {
    let over = max(c - vec3<f32>(0.7), vec3<f32>(0.0));
    return min(c, vec3<f32>(0.7)) + 0.3 * (vec3<f32>(1.0) - exp(-over / 0.3));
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
    let mask_size = u.size_mask.zw;
    let height_range = u.height_sea.xy;
    let sea = u.height_sea.z;
    let tide = u.height_sea.w;
    let waves = u.params0.x;
    let time = u.params0.y;
    let exposure = u.params0.z;
    let bias = u.params0.w;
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
        let lq = u.light * vec4<f32>(v_world, 1.0);
        let p_xy = vec2<f32>(lq.x * 0.5 + 0.5, 0.5 - lq.y * 0.5);
        let p_z = lq.z;
        let edge = min(p_xy, 1.0 - p_xy);
        if (min(edge.x, edge.y) > 0.0) {
            let t_step = 1.0 / 4096.0;
            var s_sum = 0.0;
            for (var i = 0; i < 4; i = i + 1) {
                let o = vec2<f32>(f32((i & 1) * 2 - 1), f32((i & 2) - 1)) * t_step;
                s_sum += textureSampleCompareLevel(u_shadow, s_shadow, p_xy + o, p_z - bias);
            }
            shade = mix(1.0, s_sum * 0.25, smoothstep(0.0, 0.08, min(edge.x, edge.y)));
        }
    }

    let light = amb * (0.6 + 0.4 * n.y) + sun_col * max(dot(n, sun), 0.0) * shade;
    var col = vec3<f32>(0.0);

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
        if (has_terrain_normal != 0) {
            let nw = smoothstep(sat_norm_start, max(sat_norm_end, sat_norm_start + 1.0), dist);
            let gn = textureSampleGrad(u_terrain_normal, s_linear_clamp, uv, uv_dx, uv_dy).xyz * 2.0 - 1.0;
            let strength = clamp(terrain_norm_power * 0.22, 0.0, 1.5) * nw;
            bn = normalize(bn + vec3<f32>(gn.x, 0.0, gn.y) * strength);
        }
        let s0 = select(full_detail_dist, 0.0, ortho != 0);
        let s1 = select(surface_range, surface_range * 3.7, ortho != 0);
        let near = 1.0 - smoothstep(s0, s1, dist);
        if (near > 0.002) {
            var t = t_base;
            let share = vec4<f32>(wa, wb, wc, wd);
            let pfade = near * (1.0 - smoothstep(12.0, 40.0, dist)) * select(1.0, 0.0, ortho != 0);
            let hb = wb > 0.001;
            let hc = wc > 0.001;
            let hd = wd > 0.001;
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
        if (has_sea != 0) {
            let lvl = seaLevel(v_world.xz, sea, tide, waves, time);
            let reach = sea + tide + waves + 0.25;
            var wet = select(1.0 - smoothstep(lvl, max(reach, lvl + 0.05), v_world.y), 1.0, v_world.y < lvl);
            wet *= step(lvl - 40.0, v_world.y);
            let dark = clamp(wet_floor * 0.48, 0.0, 0.65);
            alb *= mix(1.0, select(1.0 - dark, 1.0 - dark * 1.45, v_world.y < lvl), wet);
        }
        let sky = amb * (0.6 + 0.4 * n.y);
        let A = pow(max(sky, vec3<f32>(0.0)), vec3<f32>(2.2));
        let S = pow(max(sky + sun_col, vec3<f32>(0.0)), vec3<f32>(2.2)) - A;
        col = pow(max(pow(max(alb, vec3<f32>(0.0)), vec3<f32>(2.2)) * (A + S * max(dot(bn, sun), 0.0) * shade), vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    } else if (mode == 1) {
        col = sat;
    } else if (mode == 2) {
        col = pal(maskAt(vec2<i32>(floor(uv * mask_size))));
    } else if (mode == 3) {
        col = vec3<f32>(0.62) * light;
    } else if (mode == 4) {
        let t = (v_world.y - height_range.x) / max(height_range.y - height_range.x, 1.0);
        col = ramp(t) * (0.45 + 0.55 * max(dot(n, sun), 0.0) / 0.8);
    } else if (mode == 5) {
        let s = degrees(acos(clamp(n.y, -1.0, 1.0)));
        col = mix(vec3<f32>(0.15, 0.52, 0.25), vec3<f32>(0.92, 0.78, 0.18), smoothstep(10.0, 20.0, s));
        col = mix(col, vec3<f32>(0.88, 0.22, 0.10), smoothstep(22.0, 42.0, s));
        col = mix(col, vec3<f32>(0.45, 0.05, 0.45), smoothstep(42.0, 55.0, s));
    } else if (mode == 6) {
        let w = select(0.0, textureSampleLevel(u_flow, s_linear_clamp, v_world.xz / world_m, 0.0).r, has_flow != 0);
        col = vec3<f32>(0.66, 0.62, 0.55) * light;
        col = mix(col, vec3<f32>(0.35, 0.62, 0.85), smoothstep(0.35, 0.6, w));
        col = mix(col, vec3<f32>(0.05, 0.2, 0.75), smoothstep(0.6, 0.85, w));
    } else {
        let dd = select(0.0, textureSampleLevel(u_density, s_linear_clamp, v_world.xz / world_m, 0.0).r, has_density != 0);
        col = vec3<f32>(0.58, 0.56, 0.52) * light;
        var heat = mix(vec3<f32>(0.15, 0.68, 0.30), vec3<f32>(0.95, 0.82, 0.15), smoothstep(0.05, 0.55, dd));
        heat = mix(heat, vec3<f32>(0.92, 0.14, 0.10), smoothstep(0.55, 0.95, dd));
        col = mix(col, heat, smoothstep(0.01, 0.12, dd) * 0.82);
    }

    if (has_loot == 2) {
        // A picture over the map, such as its biomes: the light of the ground shows through.
        let over = textureSampleLevel(u_loot, s_linear_clamp, v_world.xz / world_m, 0.0);
        col = mix(col, over.rgb * (0.35 + 0.75 * light), over.a * 0.62);
    } else if (has_loot != 0) {
        let ld = textureSampleLevel(u_loot, s_linear_clamp, v_world.xz / world_m, 0.0).r;
        var lheat = mix(vec3<f32>(0.15, 0.68, 0.30), vec3<f32>(0.95, 0.82, 0.15), smoothstep(0.05, 0.55, ld));
        lheat = mix(lheat, vec3<f32>(0.92, 0.14, 0.10), smoothstep(0.55, 0.95, ld));
        col = mix(col, lheat, smoothstep(0.01, 0.12, ld) * 0.82);
    }

    if (u.grid.x > 0.0) {
        let g = abs(fract(v_world.xz / u.grid.x - 0.5) - 0.5) / max(grid_x_fw, vec2<f32>(1e-5));
        col = mix(col, vec3<f32>(0.1, 0.15, 0.2), (1.0 - clamp(min(g.x, g.y), 0.0, 1.0)) * 0.35);
    }
    if (u.grid.y > 0.0) {
        let g = abs(fract(v_world.xz / u.grid.y - 0.5) - 0.5) / max(grid_y_fw, vec2<f32>(1e-5));
        col = mix(col, vec3<f32>(1.0, 0.7, 0.2), (1.0 - clamp(min(g.x, g.y), 0.0, 1.0)) * 0.5);
    }
    if (u.grid.z > 0.0) {
        let g = abs(fract(contour_l - 0.5) - 0.5) / max(contour_fw, 1e-5);
        col = mix(col, vec3<f32>(0.2, 0.1, 0.05), (1.0 - clamp(g, 0.0, 1.0)) * 0.45 * (1.0 - smoothstep(0.15, 0.5, contour_fw)));
        let major = abs(fract(contour_l / 5.0 - 0.5) - 0.5) / max(contour_m_fw, 1e-5);
        col = mix(col, vec3<f32>(0.16, 0.07, 0.03), (1.0 - clamp(major * 0.6, 0.0, 1.0)) * 0.6 * (1.0 - smoothstep(0.15, 0.5, contour_m_fw)));
    }
    if (u.brush.z > 0.0) {
        let px = max(brush_px, 1e-5);
        let ring = 1.0 - clamp(abs(bd - u.brush.z) / px, 0.0, 1.0);
        let inner = 1.0 - clamp(abs(bd - u.brush.z * (1.0 - u.brush.w)) / px, 0.0, 1.0);
        let fill = select(0.0, 0.10, bd < u.brush.z);
        col = mix(col, u.brush_color.rgb, max(max(ring, inner * 0.5), fill));
    }
    if (ortho == 0 && mode <= 1) {
        col = mix(col, u.fog_color.xyz, fogFactor(v_world, dist, fog_val, haze_dist, haze_fog, vol_fog_offset, fog_sea));
    }
    if (mode <= 1) {
        col = tone(col * exposure);
    }
    return vec4<f32>(col, 1.0);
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
    size_fog: vec4<f32>,
    params0: vec4<f32>,
    params1: vec4<f32>,
    params2: vec4<f32>,
    flags: vec4<i32>,
    fog_color: vec4<f32>,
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

fn tone(c: vec3<f32>) -> vec3<f32> {
    let over = max(c - vec3<f32>(0.7), vec3<f32>(0.0));
    return min(c, vec3<f32>(0.7)) + 0.3 * (vec3<f32>(1.0) - exp(-over / 0.3));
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
    let exposure = u.params0.x;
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
        let sky = u.amb_haze.xyz * (0.6 + 0.4 * n.y);
        let A = pow(max(sky, vec3<f32>(0.0)), vec3<f32>(2.2));
        let S = pow(max(sky + u.sun_col_haze.xyz, vec3<f32>(0.0)), vec3<f32>(2.2)) - A;
        var col = pow(max(pow(max(alb, vec3<f32>(0.0)), vec3<f32>(2.2)) * (A + S * max(dot(bn, u.sun_fog.xyz), 0.0)), vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        if (!ortho) {
            col = mix(col, u.fog_color.xyz, fogFactor(v_world, dist, u.sun_fog.w, u.sun_col_haze.w, u.amb_haze.w, u.size_fog.z, u.size_fog.w));
        }
        return vec4<f32>(tone(col * exposure), 1.0);
    } else {
        var col = sat;
        if (!ortho) {
            col = mix(col, u.fog_color.xyz, fogFactor(v_world, dist, u.sun_fog.w, u.sun_col_haze.w, u.amb_haze.w, u.size_fog.z, u.size_fog.w));
        }
        return vec4<f32>(tone(col * exposure), 1.0);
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
        u.eye_sea.xyz, u.flags.y != 0, u.sun_fog.xyz, u.sun_col_haze.xyz, u.water_col_exp.w, time,
        u.sun_fog.w, u.sun_col_haze.w, u.amb_haze.w, u.water_deep_fog.w, u.foam_col_fog.w,
        u.wave0.z, u.wave0.w, u.flags.x, u.wave1.x,
        u.foam_col_fog.xyz, u.wave1.y, u.wave1.z, u.wave1.w, u.wave2.w,
        u_ripples, s_ripples, u.fog_color,
    );
}
"#
    )
}

const MESH_TYPES_WGSL: &str = r#"
struct MeshFrameUniforms {
    vp: mat4x4<f32>,
    light: mat4x4<f32>,
    cam_cell: vec4<f32>,
    eye_exp: vec4<f32>,
    sun_fog: vec4<f32>,
    sun_col_haze: vec4<f32>,
    amb_haze: vec4<f32>,
    water_deep_fog: vec4<f32>,
    foam_col_fog: vec4<f32>,
    size_time_bias: vec4<f32>,
    wave0: vec4<f32>,
    wave1: vec4<f32>,
    flags: vec4<i32>,
    fog_color: vec4<f32>,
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

pub(super) fn mesh_wgsl() -> String {
    format!(
        "{MESH_TYPES_WGSL}\n{HEIGHT_WGSL}\n{FOG_WGSL}\n{WATER_WGSL}\n{}",
        r#"
@group(0) @binding(0) var<uniform> u: MeshFrameUniforms;
@group(0) @binding(1) var s_tex: sampler;
@group(0) @binding(2) var s_shadow: sampler_comparison;
@group(0) @binding(3) var s_env: sampler;

@group(1) @binding(0) var u_height: texture_2d<f32>;
@group(1) @binding(1) var u_shadow: texture_depth_2d;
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

@vertex
fn vs_main(in: MeshVsIn) -> MeshVsOut {
    let p = vec4<f32>(in.a_pos, 1.0);
    let len = vec3<f32>(in.i_r0.z, in.i_r1.z, in.i_r2.z);
    let lz = max(length(len), 1e-4);
    let dir = len / lz;
    let down = select(1.0, -1.0, dir.y > 0.002);
    let fd = normalize(dir.xz + vec2<f32>(1e-5)) * down;
    var v_world = vec3<f32>(dot(in.i_r0, p), dot(in.i_r1, p), dot(in.i_r2, p));
    let conform = i32(d.flags.y);
    if (conform != 0) {
        let size = u.size_time_bias.xy;
        let cell = u.cam_cell.w;
        let ground = sampleHeightTexel(u_height, v_world.xz / cell, size);
        let org_ground = sampleHeightTexel(u_height, vec2<f32>(in.i_r0.w, in.i_r2.w) / cell, size);
        let raised = max(in.i_r1.w - org_ground, 0.0);
        let above = select(v_world.y - in.i_r1.w, in.a_pos.y * length(vec3<f32>(in.i_r0.y, in.i_r1.y, in.i_r2.y)) + raised + d.flags.x, conform == 2);
        v_world.y = ground + above + 0.05 + distance(v_world, u.eye_exp.xyz) * 0.0008;
    }
    let n = vec4<f32>(in.a_normal, 0.0);
    let r = vec3<f32>(in.a_pos.x, 0.0, in.a_pos.z);
    let s = vec4<f32>(normalize(vec3<f32>(r.x, length(r) * 0.55 + 0.35, r.z)), 0.0);
    var out: MeshVsOut;
    out.v_flow = vec3<f32>(fd, clamp(0.55 + abs(dir.y) * 25.0, 0.55, 2.5));
    out.v_world = v_world;
    out.v_n = normalize(vec3<f32>(dot(in.i_r0, n), dot(in.i_r1, n), dot(in.i_r2, n)));
    out.v_round = vec3<f32>(dot(in.i_r0, s), dot(in.i_r1, s), dot(in.i_r2, s));
    out.v_uv = in.a_uv;
    out.v_uv2 = in.a_uv2;
    out.v_tint = in.i_tint;
    out.pos = u.vp * vec4<f32>(v_world - u.cam_cell.xyz, 1.0);
    return out;
}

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

// Tilts the normal as the game does: red leans it towards growing U, green towards growing V.
// p1 and p2 are the screen derivatives of the position, a and b those of the UV (y goes down).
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

fn tone(c: vec3<f32>) -> vec3<f32> {
    let over = max(c - vec3<f32>(0.7), vec3<f32>(0.0));
    return min(c, vec3<f32>(0.7)) + 0.3 * (vec3<f32>(1.0) - exp(-over / 0.3));
}

fn lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

// The colour `c` (linear) under a macro map. The map is laid over it like paint, as thick as its
// alpha says: at 1 nothing of `c` is left. Measured in the game, for Super and the older shaders
// with a macro map. The detail map then darkens or lightens both; it holds plain numbers.
fn under_macro(c: vec3<f32>, mc: vec4<f32>) -> vec3<f32> {
    return mix(c, lin(mc.rgb), mc.a);
}

// What a macro map multiplies a layer of Multi by. The map says what colour the layer has on the
// whole, so it is divided by the layer's mean colour: its smallest mipmap, as the game takes it.
// The pattern of the layer stays, and it gets at most twice as bright. Measured in the game.
fn macro_tint(tex: texture_2d<f32>, i: i32, uv: vec2<f32>, mc: vec4<f32>) -> vec3<f32> {
    let mean = lin(apply_swizzle(textureSampleLevel(tex, s_tex, uv, 100.0), i).rgb);
    return mix(vec3<f32>(1.0), min(lin(mc.rgb) / max(mean, vec3<f32>(0.0001)), vec3<f32>(2.0)), mc.a);
}

fn shadow(v_world: vec3<f32>, n: vec3<f32>) -> f32 {
    if (u.flags.y == 0) { return 1.0; }
    let q = u.light * vec4<f32>(v_world + n * 0.15, 1.0);
    let p_xy = vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5);
    let p_z = q.z;
    let edge = min(p_xy, 1.0 - p_xy);
    if (min(edge.x, edge.y) <= 0.0) { return 1.0; }
    let t = 1.0 / 4096.0;
    var s = 0.0;
    let bias = u.size_time_bias.w * 1.25;
    for (var i = 0; i < 4; i = i + 1) {
        let dd = vec2<f32>(f32((i & 1) * 2 - 1), f32((i & 2) - 1)) * t;
        s += textureSampleCompareLevel(u_shadow, s_shadow, p_xy + dd, p_z - bias);
    }
    return mix(1.0, s * 0.25, smoothstep(0.0, 0.08, min(edge.x, edge.y)));
}

// Set for the pipeline that does not blend: its alpha is free to tell leaves and grass (0) from the
// rest (1) to the ambient occlusion.
override marks_leaves: bool = false;

// `ccw`: the corners go counter-clockwise on the screen, which is the back of a face.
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
    let exposure = u.eye_exp.w;
    let sun = u.sun_fog.xyz;
    let fog = u.sun_fog.w;
    let sun_col = u.sun_col_haze.xyz;
    let haze_dist = u.sun_col_haze.w;
    let amb = u.amb_haze.xyz;
    let haze_fog = u.amb_haze.w;
    let time = u.size_time_bias.z;
    let mode = m.mode_tex.x;
    let textured = select(m.mode_tex.y, 0, d.flags.w != 0.0);

    if (mode == 3) {
        let depth = v_world.y - sampleHeightTexel(u_height, v_world.xz / u.cam_cell.w, u.size_time_bias.xy);
        // Derive flow direction from UV +V tangent in world XZ so curved river meshes (placed at yaw=0)
        // always flow cleanly downstream along every bend instead of along the instance Z axis.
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
            // Still water has none of the lines of a stream.
            sg *= fade * clamp(speed * 0.8 - 0.1, 0.0, 1.0);
        }
        let foam = smoothstep(0.72, 0.95, streak) * 0.12 * fade * smoothstep(0.6, 1.5, in.v_flow.z);
        let wave = d.pond_fx_alpha_clip.x;
        var wcol = shadeWater(
            v_world, max(depth, 0.3), foam, max(d.pond_body.a, 0.1), d.pond_body.rgb, wave * 2.2, sg * step(0.01, wave), water_dx, water_dy,
            eye, u.flags.x != 0, sun, sun_col, exposure, time,
            fog, haze_dist, haze_fog, u.water_deep_fog.w, u.foam_col_fog.w,
            u.wave0.x, u.wave0.y, u.flags.w, u.wave0.z,
            u.foam_col_fog.xyz, u.wave0.w, u.wave1.x, u.wave1.y, u.wave1.z,
            u_ripples, s_env, u.fog_color,
        );
        let wt = textureSampleLevel(u_tex, s_tex, v_world.xz / 18.0, 0.0);
        if (d.pond_fx_alpha_clip.y > 0.001 && textured != 0) {
            let lightc = amb + sun_col * max(sun.y, 0.0);
            let tc = lin(wt.rgb) * lightc * exposure;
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
    var sh = select(mix(1.0, shadow(v_world, vec3<f32>(0.0, 1.0, 0.0)), 0.3), shadow(v_world, N), lit_sides);
    if (mode == 4) {
        let d_sun = dot(N, sun);
        ndl = max((d_sun + 0.35) / 1.35, 0.0) + 0.3 * max(-d_sun, 0.0) * (0.4 + 0.6 * pow(max(dot(V, -sun), 0.0), 2.0));
        sh = mix(1.0, shadow(v_world, sun * 3.0), 0.8);
    }
    let sky = amb * select(0.75, 1.0, lit_sides);
    let A = lin(sky);
    let S = lin(sky + sun_col * 0.92) - A;
    var lit = c.rgb * (A * ao * kA + S * (kD * ndl * sh * shade + kF * (0.4 + 0.6 * sh)) + kE);
    var alpha = select(d.pond_fx_alpha_clip.z, c.a, decal);
    let strength = max(spec.r, max(spec.g, spec.b));
    if (strength > 0.0) {
        let H = normalize(V + sun);
        let focus = clamp((gloss + 2.0) / 16.0, 0.08, 4.0);
        lit += S * spec * focus * pow(max(dot(N, H), 0.0), gloss) * sh * step(0.0, dot(N, sun));
        let f = m.top_f0.w + (1.0 - m.top_f0.w) * pow(1.0 - max(dot(N, V), 0.0), 5.0);
        let sm = clamp(smoothness, 0.0, 1.0);
        let env = lin(environment(normalize(mix(reflect(-V, N), N, (1.0 - sm) * 0.6)), sun.y, u.flags.z, u_env_tex, s_env, u.fog_color.xyz));
        if (mode == 5) {
            lit = mix(lit, env, f);
            alpha = max(c.a, f);
        } else {
            lit += env * mix(vec3<f32>(1.0), c.rgb * 2.0, 0.6) * min(f, 0.6) * min(strength, 1.0) * 0.4 * ao * (0.15 + 0.85 * sm * sm);
        }
    }
    if (in.v_tint.a >= 0.99) {
        lit = mix(lit, lin(in.v_tint.rgb), 0.55);
    }
    let shown = mix(pow(max(lit, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)), u.fog_color.xyz, fogFactor(v_world, dist, fog, haze_dist, haze_fog, u.water_deep_fog.w, u.foam_col_fog.w));
    if (marks_leaves) { alpha = select(1.0, 0.0, mode == 4); }
    return vec4<f32>(tone(shown * exposure), select(alpha, 1.0, in.v_tint.a >= 0.99));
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
    exposure: vec4<f32>,
    fog_color: vec4<f32>,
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
    let A = lin(u.amb_sea.xyz * 0.75);
    let S = lin(u.amb_sea.xyz * 0.75 + u.sun_col_vol.xyz * 0.92) - A;
    let lit = lin(c.rgb) * (A * 0.85 + S * 0.42);
    let dist = distance(in.v_world, u.eye_haze.xyz);
    let ff = fogFactor(in.v_world, dist, u.cam_fog.w, u.right_haze.w, u.eye_haze.w, u.sun_col_vol.w, u.amb_sea.w);
    let e = mix(pow(max(lit, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)), u.fog_color.xyz, ff) * u.exposure.x;
    let over = max(e - vec3<f32>(0.7), vec3<f32>(0.0));
    return vec4<f32>(min(e, vec3<f32>(0.7)) + 0.3 * (vec3<f32>(1.0) - exp(-over / 0.3)), 1.0);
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
// The domes of the game's sky: atmosphere, high clouds, clouds and hills of two stages.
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

// Integer hash of a lattice cell. The classic `fract(sin(x) * 43758.5)` hash breaks down on
// D3D12/Vulkan: their `sin` is imprecise for large arguments, so the cloud noise fell apart into
// flat rectangular slabs. Integer math gives the same result on every GPU.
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
    // Rotate each octave so the value noise does not line up along the axes.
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
    return vec3<f32>(0.88, 0.92, 1.0) * star * 3.2 * smoothstep(0.02, 0.25, d.y);
}

fn channel(c: vec4<f32>, i: u32) -> f32 {
    if (i == 0u) { return c.r; }
    if (i == 1u) { return c.g; }
    if (i == 2u) { return c.b; }
    if (i == 3u) { return c.a; }
    return 1.0;
}

fn picture(tex: texture_2d<f32>, i: i32, uv: vec2<f32>) -> vec4<f32> {
    // Round the compass it goes on, up and down it stops at the edge.
    let half_texel = 0.5 / f32(textureDimensions(tex).y);
    let at = vec2<f32>(uv.x, clamp(uv.y, half_texel, 1.0 - half_texel));
    let c = textureSampleLevel(tex, s_repeat, at, 0.0);
    let o = u.order[i];
    let v = vec4<f32>(channel(c, o.x), channel(c, o.y), channel(c, o.z), channel(c, o.w));
    return mix(v, vec4<f32>(1.0) - v, u.inverted[i]);
}

// The sky as the game draws it; `dz_core::sky` tells where the formulas come from.
fn gameSky(d: vec3<f32>, sun: vec3<f32>, stars: f32) -> vec3<f32> {
    let height = degrees(asin(clamp(d.y, -1.0, 1.0)));
    let round = atan2(d.x, d.z) / 6.2831853;
    let v = 1.0 - height / 90.0 * 0.9938 - 0.0034;
    let air = picture(u_air, 0, vec2<f32>(round, v)).rgb;
    let far_uv = vec2<f32>(round - u.game.z, v);
    let high = mix(picture(u_far_a, 1, far_uv), picture(u_far_b, 2, far_uv), u.game.y);
    let cloud_uv = vec2<f32>(round - u.game.w, v);
    let cloud = mix(picture(u_cloud_a, 3, cloud_uv), picture(u_cloud_b, 4, cloud_uv), u.game.y);

    // The colours of a low sun rise well above it.
    let sun_height = max(asin(clamp(sun.y, -1.0, 1.0)), radians(18.0));
    let flat_sun = normalize(sun.xz + vec2<f32>(1e-5, 0.0));
    let glow_at = vec3<f32>(flat_sun.x * cos(sun_height), sin(sun_height), flat_sun.y * cos(sun_height));
    let away = degrees(acos(clamp(dot(d, glow_at), -1.0, 1.0))) / 31.0;
    let light = mix(u.light_sky.xyz, u.light_sun.xyz, exp(-away * away));

    var c = mix(air, high.rgb, high.a) * light;
    c = mix(c, cloud.rgb * u.light_sky.xyz, cloud.a);

    // The sun and its bloom.
    let off = degrees(acos(clamp(dot(d, sun), -1.0, 1.0)));
    let disc = 12.0 * exp(-off * off / 45.0) + 1.2 * exp(-off / 7.0);
    let open = u.light_sky.w * (1.0 - 0.75 * cloud.a) * smoothstep(-0.03, 0.03, sun.y);
    c += normalize(u.light_sun.xyz + vec3<f32>(1e-4)) * disc * open;

    // Far hills stand on the horizon dome, and the haze lies over their feet.
    let hills_v = 1.0 - min(0.003 + (height + 0.38) * 0.0186, d.y + 0.0235 * (1.0 - height / 70.0));
    let hills_uv = vec2<f32>(round, hills_v);
    let hills = mix(picture(u_hills_a, 5, hills_uv), picture(u_hills_b, 6, hills_uv), u.game.y);
    c = mix(c, hills.rgb * u.light_sky.xyz, hills.a);
    c = mix(c, u.light_haze.xyz, 1.0 - smoothstep(0.0, 2.5, height));

    var shown = pow(vec3<f32>(1.0) - exp(-max(c, vec3<f32>(0.0))), vec3<f32>(0.53));
    let night = 1.0 - smoothstep(-0.2, -0.05, sun.y);
    if (stars > 0.001 && night > 0.01 && d.y > 0.02) {
        shown += starLight(d) * stars * night * (1.0 - cloud.a) * (1.0 - high.a);
    }
    return shown;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let sun = u.sun_overcast.xyz;
    let overcast = u.sun_overcast.w;
    let exposure = u.f_exp.w;
    let time = u.r_time.w;
    let stars = u.u_stars.w;
    let d = normalize(u.f_exp.xyz + u.r_time.xyz * in.ndc.x * u.t_flags.x + u.u_stars.xyz * in.ndc.y * u.t_flags.y);
    if (u.game.x != 0.0) {
        return vec4<f32>(gameSky(d, sun, stars) * exposure, 1.0);
    }
    let h = clamp(d.y, -0.05, 1.0);
    var c = mix(vec3<f32>(0.73, 0.79, 0.86), vec3<f32>(0.38, 0.53, 0.74), pow(max(h, 0.0), 0.55));
    let day = smoothstep(-0.12, 0.3, sun.y);
    let auv = vec2<f32>(atan2(d.x, d.z) / 6.2831853 + 0.5, 1.0 - clamp(asin(clamp(d.y, 0.0, 1.0)) / 1.5707963, 0.0, 1.0));
    let euv = vec2<f32>(atan2(d.x, d.z) / 6.2831853 + 0.5, 0.5 - asin(clamp(d.y, -1.0, 1.0)) / 3.14159265);
    let atmo = textureSampleLevel(u_atmo_tex, s_clamp, auv, 0.0).rgb;
    let env = textureSampleLevel(u_env_tex, s_repeat, euv, 0.0).rgb;
    if (u.t_flags.z != 0.0 && d.y >= -0.05) {
        c = mix(c, atmo, 0.72 * smoothstep(-0.05, 0.15, d.y));
    } else if (u.t_flags.w != 0.0 && d.y >= -0.05) {
        c = mix(c, env, 0.55);
    }
    c = mix(vec3<f32>(0.09, 0.11, 0.2), c, day);
    c = mix(c, vec3<f32>(0.95, 0.6, 0.38), (1.0 - smoothstep(0.0, 0.45, sun.y)) * smoothstep(0.35, 0.0, abs(h)) * 0.55 * smoothstep(-0.1, 0.05, sun.y));
    var cloud_mask = 0.0;
    if (d.y > 0.0) {
        let q = d.xz / (d.y + 0.12) * 0.9 + vec2<f32>(time * 0.004, time * 0.0015);
        let thr = mix(0.42, 0.18, clamp(overcast, 0.0, 1.0));
        let cover = smoothstep(thr, thr + 0.36, fbm(q * vec2<f32>(1.0, 2.2)) * 0.75 + fbm(q * 3.1) * 0.25);
        let cloud = mix(vec3<f32>(0.62, 0.66, 0.72), vec3<f32>(0.95, 0.96, 0.97), day) * (0.8 + 0.2 * max(sun.y, 0.0));
        cloud_mask = cover * mix(0.7, 0.92, clamp(overcast, 0.0, 1.0)) * smoothstep(0.0, 0.22, d.y);
        c = mix(c, cloud, cloud_mask);
    }
    let night = 1.0 - smoothstep(-0.14, 0.06, sun.y);
    if (stars > 0.001 && night > 0.01 && d.y > 0.02) {
        c += starLight(d) * stars * night * (1.0 - cloud_mask);
    }
    let s = max(dot(d, sun), 0.0);
    c += vec3<f32>(1.0, 0.9, 0.75) * (pow(s, 400.0) * 1.2 + pow(s, 12.0) * 0.08) * (1.0 - cloud_mask * 0.85);
    return vec4<f32>(c * exposure, 1.0);
}
"#;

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

// Where the surface in a texel of the depth is. Always told from the middle of that texel: the
// pixels of this pass are larger and their middles fall between two texels, where rounding takes
// one row or the other. Depth of one with the place of the other is a point off the surface, and
// whole rows of flat ground came out darker.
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
    // A little off the middle, so that rounding always takes the same of the texels round it.
    let here = texelAt(in.uv - 0.25 * u.texel_ao.xy);
    if (textureLoad(u_depth, here, 0) >= 1.0) {
        return vec4<f32>(0.0, 1.0e4, 0.0, 1.0);
    }
    let p = posOf(here);
    let dist = length(p);
    let fade = 1.0 - smoothstep(110.0, 200.0, dist);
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
    let radius = u.look.x * clamp(dist * 0.06, 0.25, 1.5);
    let cell = vec2<i32>(in.pos.xy) & vec2<i32>(3, 3);
    let step16 = TURN[cell.y * 4 + cell.x];
    let turn = (step16 + 0.5) * (6.2832 / 16.0);
    let shift = fract(step16 * 0.618034);
    let ao_n = max(i32(u.texel_ao.z), 1);
    var occ = 0.0;
    for (var i = 0; i < ao_n; i = i + 1) {
        let k = (f32(i) + shift) / f32(ao_n);
        let a = turn + f32(i) * 2.39996;
        let dir = (t * cos(a) + b * sin(a)) * sqrt(k) + n * sqrt(1.0 - k * 0.85);
        let s = p + dir * radius * mix(0.25, 1.0, k);
        let q = u.proj * vec4<f32>(s, 1.0);
        let q_ndc = q.xy / q.w;
        let suv = vec2<f32>(q_ndc.x * 0.5 + 0.5, 0.5 - q_ndc.y * 0.5);
        if (q.w <= 0.0 || suv.x < 0.0 || suv.y < 0.0 || suv.x > 1.0 || suv.y > 1.0) { continue; }
        let w = posOf(texelAt(suv)) - p;
        let l = length(w);
        if (l < 1e-3) { continue; }
        occ += clamp((dot(w, n) / l - 0.15) / 0.85, 0.0, 1.0) * (1.0 - smoothstep(radius, radius * 2.0, l));
    }
    let shut = min(1.4 * occ / f32(ao_n), 1.0);
    return vec4<f32>(fade * u.look.y * (1.0 - pow(1.0 - shut, u.look.z)), dist, 0.0, 1.0);
}
"#;

pub(super) const POST_WGSL: &str = r#"
struct PostUniforms {
    texels: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: PostUniforms;
@group(0) @binding(1) var s_linear: sampler;
@group(0) @binding(2) var s_nearest: sampler;
@group(0) @binding(3) var u_color: texture_2d<f32>;
@group(0) @binding(4) var u_occl: texture_2d<f32>;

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
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn fxaa(uv: vec2<f32>, texel: vec2<f32>) -> vec3<f32> {
    let m = textureSampleLevel(u_color, s_linear, uv, 0.0).rgb;
    let lnw = luma(textureSampleLevel(u_color, s_linear, uv + vec2<f32>(-1.0, -1.0) * texel, 0.0).rgb);
    let lne = luma(textureSampleLevel(u_color, s_linear, uv + vec2<f32>(1.0, -1.0) * texel, 0.0).rgb);
    let lsw = luma(textureSampleLevel(u_color, s_linear, uv + vec2<f32>(-1.0, 1.0) * texel, 0.0).rgb);
    let lse = luma(textureSampleLevel(u_color, s_linear, uv + vec2<f32>(1.0, 1.0) * texel, 0.0).rgb);
    let lm = luma(m);
    let lo = min(lm, min(min(lnw, lne), min(lsw, lse)));
    let hi = max(lm, max(max(lnw, lne), max(lsw, lse)));
    if (hi - lo < max(0.03, hi * 0.125)) { return m; }
    var dir = vec2<f32>(-((lnw + lne) - (lsw + lse)), (lnw + lsw) - (lne + lse));
    let reduce = max((lnw + lne + lsw + lse) * 0.03125, 0.0078125);
    dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + reduce), vec2<f32>(-8.0), vec2<f32>(8.0)) * texel;
    let a = 0.5 * (
        textureSampleLevel(u_color, s_linear, uv + dir * (1.0 / 3.0 - 0.5), 0.0).rgb +
        textureSampleLevel(u_color, s_linear, uv + dir * (2.0 / 3.0 - 0.5), 0.0).rgb
    );
    let b = a * 0.5 + 0.25 * (
        textureSampleLevel(u_color, s_linear, uv - dir * 0.5, 0.0).rgb +
        textureSampleLevel(u_color, s_linear, uv + dir * 0.5, 0.0).rgb
    );
    let lb = luma(b);
    return select(b, a, lb < lo || lb > hi);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let texel = u.texels.xy;
    let otexel = u.texels.zw;
    var col = select(textureSampleLevel(u_color, s_linear, uv, 0.0).rgb, fxaa(uv, texel), u.params.y != 0.0);
    if (u.params.x != 0.0) {
        let c = textureSampleLevel(u_occl, s_nearest, uv, 0.0).rg;
        if (c.g < 1.0e3) {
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
            // The normals of leaves and grass come out of the depth at random: at full strength they
            // would turn into black specks. The mesh shader marks them in the alpha of the view.
            let leaves = 1.0 - textureSampleLevel(u_color, s_linear, uv, 0.0).a;
            col *= 1.0 - mix(1.0, u.params.z, leaves) * sum / max(weight, 1e-3);
        }
    }
    return vec4<f32>(col, 1.0);
}
"#;
