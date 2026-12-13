//! OpenGL renderer: CDLOD terrain sampled from a height texture, instanced objects.
//!
//! The UI thread prepares plain data (`Frame`, queued uploads) and this module only touches
//! GL inside egui paint callbacks. Sculpting therefore only re-uploads the changed rectangle
//! and never rebuilds meshes.
use crate::camera::{box_outside, View};
use dz_core::terrain::{Heightmap, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use std::collections::HashMap;
use std::sync::Arc;

pub const PATCH: usize = 32;

/// Shared distance haze and height-based volumetric fog helper (`hazeDistCoef`, `hazeFogCoef`, `volFogOffset`).
const FOG_GLSL: &str = r#"
uniform float u_fog, u_haze_dist, u_haze_fog, u_vol_fog_offset, u_fog_sea;
float fogFactor(vec3 wp, float dist){
  float eff = u_fog * max(u_haze_fog, 0.0) + max(u_haze_dist, 0.0) * 0.00012;
  float base = 1.0 - exp(-dist * eff);
  if (u_vol_fog_offset != 0.0) {
    float h = max((u_fog_sea + u_vol_fog_offset) - wp.y, 0.0);
    float vol = 1.0 - exp(-dist * max(eff, 0.00025) * 2.2 * clamp(h / 120.0, 0.0, 1.0));
    return clamp(max(base, vol), 0.0, 1.0);
  }
  return clamp(base, 0.0, 1.0);
}
"#;

/// Sky reflection and water surface, shared by the sea and by river and pond models.
/// The numbers follow the game's water materials: the sea's `MatOceanOld` and the
/// `MatWaterPool` of rivers and ponds.
const WATER_GLSL: &str = r#"
uniform float u_time;
uniform sampler2D u_env_tex;
uniform int u_has_env;
uniform float u_wave_amp, u_wave_freq, u_wave_persist;
uniform int u_wave_octaves;
uniform vec3 u_water_deep, u_foam_color;
uniform float u_water_sun_pow, u_water_sun_inf, u_water_grey;
vec3 environment(vec3 d){
  float day = smoothstep(-0.12, 0.3, u_sun.y);
  if (u_has_env != 0) {
    vec2 euv = vec2(atan(d.x, d.z) / 6.2831853 + 0.5, 0.5 - asin(clamp(d.y, -1.0, 1.0)) / 3.14159265);
    return texture(u_env_tex, euv).rgb * mix(0.16, 1.0, day);
  }
  if (d.y < 0.0) return mix(vec3(0.03,0.04,0.05), vec3(0.22,0.24,0.18), day);
  vec3 sky = mix(vec3(0.73,0.79,0.86), vec3(0.38,0.53,0.74), pow(d.y, 0.55));
  return mix(vec3(0.09,0.11,0.2), sky, day);
}
float hash12(vec2 p){ vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float vnoise(vec2 p){
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash12(i), hash12(i + vec2(1,0)), u.x), mix(hash12(i + vec2(0,1)), hash12(i + vec2(1,1)), u.x), u.y);
}
// Slope of the small waves: driven by the world config's waveAmplitude, waveFrequency,
// waveOctaves and wavePersistence (CAWorld defaults: 0.081, 9, 6, 0.745).
vec2 waveSlope(vec2 p, float strength){
  vec2 g = vec2(0.0);
  float a = u_wave_amp;
  float k = 0.55 * max(u_wave_freq / 9.0, 0.05);
  float persist = clamp(u_wave_persist, 0.0, 1.5);
  int octs = clamp(u_wave_octaves, 1, 12);
  // Metres a pixel spans here: waves finer than that would only flicker, as a normal map's
  // smaller mipmaps smooth them away.
  float px = max(length(fwidth(p)), 1e-4);
  for (int i = 0; i < 12; i++) {
    if (i >= octs) break;
    float r = float(i) * 2.399;
    vec2 d = vec2(cos(r), sin(r));
    vec2 e = vec2(-d.y, d.x);
    float ph = dot(d, p) * k + u_time * sqrt(9.81 * k) + 1.7 * sin(dot(e, p) * k * 0.31 + float(i));
    g += d * cos(ph) * a * k * (1.0 - smoothstep(0.15, 0.6, px * k / 6.2832));
    a *= persist; k *= 1.93;
  }
  return g * strength;
}
// `depth` is how deep the water is under this point, `clear` the metres light gets through
// (WaterExtinction), `body` the colour of the water itself.
vec4 shadeWater(vec3 wp, float depth, float foam, float clear, vec3 body, float strength, vec2 extra){
  float dist = distance(wp, u_eye);
  vec3 V = normalize(u_eye - wp);
  // Close up the ripples are sharp; far off they blur into a calm, mirroring surface.
  vec2 g = waveSlope(wp.xz, strength) * 0.6 + extra;
  vec3 N = normalize(vec3(-g.x, 1.0, -g.y));
  float nv = max(dot(N, V), 0.0);
  float f = 0.02 + 0.98 * pow(1.0 - nv, 5.0);
  vec3 lightc = u_amb + u_sun_col * max(u_sun.y, 0.0);
  // Light the water itself sends back, and how much of the bed shows through it: the light
  // goes down to the bed and back up along the view.
  // The deep colour of the material lightened toward DeepMapAlphaColor.
  vec3 scatter = (body * 2.0 + u_water_deep * 0.25) * lightc;
  float path = max(depth, 0.0) * (1.0 + 1.0 / max(V.y, 0.1));
  float T = exp(-path * 2.5 / max(clear, 0.1));
  vec3 r = reflect(-V, N);
  // At grazing angles a wave can reflect below the horizon; the water still mirrors the sky.
  vec3 refl = environment(vec3(r.x, abs(r.y), r.z)) * vec3(0.9, 0.94, 0.97);
  vec3 H = normalize(V + u_sun);
  // Sharp glints of the sun (SunPower, SunInfluence), which break up into sparkles on the ripples.
  vec3 spec = u_sun_col * pow(max(dot(N, H), 0.0), max(u_water_sun_pow, 4.0)) * u_water_sun_inf * step(0.0, u_sun.y);
  vec3 c = scatter * (1.0 - T) * (1.0 - f) + refl * f + spec;
  float a = 1.0 - T * (1.0 - f);
  // Foam (FoamColor) lies on top.
  vec3 fc = clamp(u_foam_color * 3.0, vec3(0.0), vec3(1.0)) * lightc;
  c = mix(c, fc, foam);
  a = mix(a, 1.0, foam);
  if (u_water_grey < 0.999) {
    float luma = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(vec3(luma), c, clamp(u_water_grey, 0.0, 1.0));
  }
  float k = fogFactor(wp, dist);
  c = mix(c, vec3(0.73,0.79,0.86) * max(a, 1e-3), k);
  a = mix(a, 1.0, k);
  return vec4(c / max(a, 1e-3) * u_exposure, clamp(a, 0.0, 1.0));
}
"#;

/// How high the sea stands at a point: the tide, and the swell running up the shore and
/// back (MaxTide and MaxWave of the game's world config).
const SEA_GLSL: &str = r#"
uniform float u_tide, u_waves;
float surge(vec2 p){
  float t = u_time;
  return sin(t * 0.70 - dot(p, vec2(0.0314, 0.0236))) * 0.75 + sin(t * 0.43 + dot(p, vec2(-0.011, 0.017)) + 1.3) * 0.25;
}
float seaLevel(vec2 p){ return u_sea + u_tide + u_waves * surge(p); }
"#;

const TERRAIN_VS: &str = r#"#version 330 core
layout(location=0) in vec2 a_grid;
layout(location=1) in vec4 i_patch;
uniform mat4 u_vp;
uniform sampler2D u_height;
uniform vec2 u_size;
uniform float u_cell;
uniform float u_clip_y;
// Per-model pond look: rgb = body tint, a = clarity (m); fx = (wave strength, overlay texture blend).
uniform vec4 u_pond_body;
uniform vec2 u_pond_fx;
uniform vec3 u_eye;
uniform float u_range[20];
uniform vec3 u_cam;
out vec3 v_world;
float H(vec2 t){ return texture(u_height, (t + 0.5) / u_size).r; }
void main(){
  vec2 t = i_patch.xy + a_grid * i_patch.z;
  float y0 = H(min(t, u_size - 1.0));
  float d = distance(vec3(t.x * u_cell, y0, t.y * u_cell), u_eye);
  float r = u_range[int(i_patch.w)];
  float morph = clamp((d - r * 0.72) / (r * 0.28), 0.0, 1.0);
  vec2 g = a_grid - fract(a_grid * 0.5) * 2.0 * morph;
  vec2 m = i_patch.xy + g * i_patch.z;
  float y = H(min(m, u_size - 1.0));
  v_world = vec3(m.x * u_cell, y, m.y * u_cell);
  gl_Position = u_vp * vec4(v_world - u_cam, 1.0);
}"#;

const TERRAIN_FS: &str = r#"#version 330 core
in vec3 v_world;
out vec4 o;
uniform sampler2D u_height;
uniform vec2 u_size;
uniform float u_cell;
uniform float u_clip_y;
// Per-model pond look: rgb = body tint, a = clarity (m); fx = (wave strength, overlay texture blend).
uniform vec4 u_pond_body;
uniform vec2 u_pond_fx;
uniform float u_world;
uniform int u_mode;
uniform vec3 u_eye;
uniform sampler2D u_sat, u_detail, u_palette;
uniform int u_has_sat;
uniform vec4 u_detail_rect;
uniform usampler2D u_mask;
uniform usampler2D u_holes;
uniform int u_has_holes;
uniform sampler2D u_flow;
uniform int u_has_flow;
uniform sampler2D u_density;
uniform int u_has_density;
uniform sampler2D u_loot;
uniform int u_has_loot;
uniform vec2 u_mask_size;
uniform sampler2DArray u_layers, u_layer_normals;
uniform float u_tile;
uniform vec4 u_brush;
uniform vec4 u_brush_color;
uniform vec4 u_grid;
uniform float u_sea;
uniform int u_has_sea;
uniform vec2 u_height_range;
uniform int u_ortho;
uniform sampler2DShadow u_shadow;
uniform mat4 u_light;
uniform int u_has_shadow;
uniform vec3 u_sun, u_sun_col, u_amb;
uniform float u_exposure, u_bias, u_surface_range, u_full_detail_dist;
// Depth of the relief in the surfaces' alpha, in metres; 0 leaves them flat.
uniform float u_parallax;
// How sharply surfaces meet along their relief, 0 soft to 1 hard.
uniform float u_blend_sharp;
uniform int u_height_blend;
uniform int u_bicubic;
uniform int u_game;
uniform int u_pixels;
uniform int u_brush_shape;
uniform float u_time;
uniform sampler2D u_mid_detail;
uniform int u_has_mid_detail;
uniform sampler2D u_terrain_normal;
uniform int u_has_terrain_normal;
uniform float u_sat_norm_start, u_sat_norm_end, u_terrain_norm_power;
uniform float u_wet_floor;
//FOG
//SEA
vec3 tone(vec3 c){
  // Linear up to 0.7, then a soft shoulder so bright surfaces keep their detail.
  vec3 over = max(c - vec3(0.7), vec3(0.0));
  return min(c, vec3(0.7)) + 0.3 * (vec3(1.0) - exp(-over / 0.3));
}
const vec3 FOG = vec3(0.73, 0.79, 0.86);

float H(vec2 p){ return texture(u_height, (p / u_cell + 0.5) / u_size).r; }
vec3 normalAt(vec2 p){
  float d = u_cell;
  float x = H(p + vec2(d,0)) - H(p - vec2(d,0));
  float z = H(p + vec2(0,d)) - H(p - vec2(0,d));
  return normalize(vec3(-x, 2.0 * d, -z));
}
uint maskAt(ivec2 p){ return texelFetch(u_mask, clamp(p, ivec2(0), ivec2(u_mask_size) - 1), 0).r; }
vec3 pal(uint i){ return texelFetch(u_palette, ivec2(int(i), 0), 0).rgb; }
vec3 avg(uint i){ return texelFetch(u_palette, ivec2(int(i), 1), 0).rgb; }

// Weights of four surfaces that meet, from their share of the spot and the height of their
// relief there: the taller one shows through first, so a border follows the stones and
// clumps of the textures instead of the grid of the mask.
vec4 heightBlend(vec4 h, vec4 w){
  vec4 b = w * 1.6 + h - step(w, vec4(0.0)) * 3.0;
  float m = max(max(b.x, b.y), max(b.z, b.w)) - mix(0.45, 0.06, u_blend_sharp);
  vec4 r = max(b - m, vec4(0.0));
  return r / max(r.x + r.y + r.z + r.w, 1e-4);
}

float thash(vec2 p){ vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float tnoise(vec2 p){
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(thash(i), thash(i + vec2(1,0)), u.x), mix(thash(i + vec2(0,1)), thash(i + vec2(1,1)), u.x), u.y);
}

// Cubic B-spline weights of the four samples round a point `t` (0..1) past the second.
vec4 bspline(float t){
  float s = 1.0 - t;
  return vec4(s * s * s, 4.0 - 6.0 * t * t + 3.0 * t * t * t, 1.0 + 3.0 * t + 3.0 * t * t - 3.0 * t * t * t, t * t * t) / 6.0;
}

// The surfaces round a point of the mask and their share of it, smoothed over 4x4 pixels so
// a border is a band to blend in, not the edge of a pixel. Up to four surfaces are kept.
void surfacesAt(vec2 mp, out uvec4 ids, out vec4 share){
  ivec2 base = ivec2(floor(mp)) - 1;
  vec2 f = mp - floor(mp);
  ids = uvec4(maskAt(base + ivec2(1, 1)));
  share = vec4(0.0);
  int n = 1;
  // Bilinear when bicubic filtering is off (4 mask fetches instead of 16).
  if (u_bicubic == 0) {
    float wx[2] = float[2](1.0 - f.x, f.x);
    float wy[2] = float[2](1.0 - f.y, f.y);
    for (int j = 0; j < 2; j++) {
      for (int i = 0; i < 2; i++) {
        uint l = maskAt(base + ivec2(i + 1, j + 1));
        float w = wx[i] * wy[j];
        if (l == ids.x) share.x += w;
        else if (n > 1 && l == ids.y) share.y += w;
        else if (n > 2 && l == ids.z) share.z += w;
        else if (n > 3 && l == ids.w) share.w += w;
        else if (n == 1) { ids.y = l; share.y = w; n = 2; }
        else if (n == 2) { ids.z = l; share.z = w; n = 3; }
        else if (n == 3) { ids.w = l; share.w = w; n = 4; }
      }
    }
  } else {
    vec4 wx = bspline(f.x), wy = bspline(f.y);
    for (int j = 0; j < 4; j++) {
      for (int i = 0; i < 4; i++) {
        uint l = maskAt(base + ivec2(i, j));
        float w = wx[i] * wy[j];
        if (l == ids.x) share.x += w;
        else if (n > 1 && l == ids.y) share.y += w;
        else if (n > 2 && l == ids.z) share.z += w;
        else if (n > 3 && l == ids.w) share.w += w;
        else if (n == 1) { ids.y = l; share.y = w; n = 2; }
        else if (n == 2) { ids.z = l; share.z = w; n = 3; }
        else if (n == 3) { ids.w = l; share.w = w; n = 4; }
      }
    }
  }
  share /= max(share.x + share.y + share.z + share.w, 1e-4);
}

vec3 ramp(float t){
  t = clamp(t, 0.0, 1.0);
  vec3 a = vec3(0.13,0.34,0.20), b = vec3(0.55,0.62,0.30), c = vec3(0.56,0.42,0.28), d = vec3(0.95,0.95,0.97);
  if (t < 0.33) return mix(a,b,t/0.33);
  if (t < 0.66) return mix(b,c,(t-0.33)/0.33);
  return mix(c,d,(t-0.66)/0.34);
}

void main(){
  if (u_has_holes != 0 && texelFetch(u_holes, ivec2(floor(v_world.xz / u_cell)), 0).r > 0u) discard;
  vec2 uv = vec2(v_world.x, u_world - v_world.z) / u_world;
  vec3 n = normalAt(v_world.xz);
  float dist = distance(v_world, u_eye);
  vec3 col;
  // Surface blending: four nearest mask pixels.
  vec2 mp = uv * u_mask_size - 0.5;
  uvec4 ids;
  vec4 sh;
  surfacesAt(mp, ids, sh);
  // Hard pixels: the surface of the mask pixel the point lies in, and nothing else.
  if (u_pixels != 0) {
    ids = uvec4(maskAt(ivec2(floor(mp + 0.5))));
    sh = vec4(1.0, 0.0, 0.0, 0.0);
  }
  uint a = ids.x, b = ids.y, c = ids.z, d = ids.w;
  // Only where surfaces meet and in non-game mode: skip 12x tnoise on single-surface ground or in game mode.
  if (u_game == 0) {
    vec4 edge = clamp(sh * (1.0 - sh) * 4.0, 0.0, 1.0);
    if (max(max(edge.x, edge.y), max(edge.z, edge.w)) > 0.001) {
      vec2 gp = v_world.xz;
      vec4 wobble = vec4(tnoise(gp * 0.21), tnoise(gp * 0.21 + 37.0), tnoise(gp * 0.21 + 71.0), tnoise(gp * 0.21 + 113.0)) * 0.5
                  + vec4(tnoise(gp * 0.9), tnoise(gp * 0.9 + 19.0), tnoise(gp * 0.9 + 53.0), tnoise(gp * 0.9 + 97.0)) * 0.3
                  + vec4(tnoise(gp * 2.6), tnoise(gp * 2.6 + 7.0), tnoise(gp * 2.6 + 29.0), tnoise(gp * 2.6 + 61.0)) * 0.2 - 0.5;
      sh = max(sh + wobble * edge * 1.5 * step(0.0001, sh), vec4(0.0));
      sh /= max(sh.x + sh.y + sh.z + sh.w, 1e-4);
    }
  }
  float wa = sh.x, wb = sh.y, wc = sh.z, wd = sh.w;
  vec3 palette = pal(a)*wa + pal(b)*wb + pal(c)*wc + pal(d)*wd;

  vec3 sat = palette;
  if (u_has_sat != 0) {
    sat = texture(u_sat, uv).rgb;
    vec2 q = (uv - u_detail_rect.xy) / u_detail_rect.zw;
    vec2 e = smoothstep(vec2(0.0), vec2(0.04), q) * smoothstep(vec2(0.0), vec2(0.04), 1.0 - q);
    float k = e.x * e.y;
    if (k > 0.0) sat = mix(sat, texture(u_detail, q).rgb, k);
  }
  float shade = 1.0;
  if (u_has_shadow != 0 && u_mode == 0) {
    vec4 q = u_light * vec4(v_world, 1.0);
    vec3 p = q.xyz * 0.5 + 0.5;
    vec2 edge = min(p.xy, 1.0 - p.xy);
    if (min(edge.x, edge.y) > 0.0) {
      float t = 1.0 / 4096.0, s = 0.0;
      for (int i = 0; i < 4; i++) {
        vec2 o = vec2((i & 1) * 2 - 1, (i & 2) - 1) * t;
        s += texture(u_shadow, vec3(p.xy + o, p.z - u_bias));
      }
      shade = mix(1.0, s * 0.25, smoothstep(0.0, 0.08, min(edge.x, edge.y)));
    }
  }
  vec3 light = u_amb * (0.6 + 0.4*n.y) + u_sun_col * max(dot(n, u_sun), 0.0) * shade;

  if (u_mode == 0) { // lit, like in the game
    vec3 alb = sat;
    // Middle-distance detail texture (`midDetailTexture`, _mco) breaks up the satellite beyond fullDetailDist.
    if (u_has_mid_detail != 0 && u_ortho == 0) {
      float mid_in = smoothstep(u_full_detail_dist * 0.7, max(u_surface_range, u_full_detail_dist + 1.0), dist);
      float mid_out = 1.0 - smoothstep(450.0, 1600.0, dist);
      float mid_w = mid_in * mid_out * 0.65;
      if (mid_w > 0.002) {
        vec3 mco = texture(u_mid_detail, v_world.xz * 0.025).rgb;
        alb *= mix(vec3(1.0), mco * 2.0, mid_w);
      }
    }
    vec3 bn = n;
    // Global terrain normal map (`terrainNormalTexture`) blended over `[satelliteNormalBlendStart, satelliteNormalBlendEnd]`.
    if (u_has_terrain_normal != 0) {
      float nw = smoothstep(u_sat_norm_start, max(u_sat_norm_end, u_sat_norm_start + 1.0), dist);
      vec3 gn = texture(u_terrain_normal, uv).xyz * 2.0 - 1.0;
      float strength = clamp(u_terrain_norm_power * 0.22, 0.0, 1.5) * nw;
      bn = normalize(bn + vec3(gn.x, 0.0, gn.y) * strength);
    }
    float near = 1.0 - smoothstep(u_ortho != 0 ? 0.0 : u_full_detail_dist, u_ortho != 0 ? u_surface_range * 3.7 : u_surface_range, dist);
    if (near > 0.002) {
      vec2 t = v_world.xz * u_tile;
      vec2 dx = dFdx(t), dy = dFdy(t);
      vec4 share = vec4(wa, wb, wc, wd);
      // Parallax: the relief in the alpha is walked down along the view, so the stones and
      // ruts of a surface stand out of the ground. Only close up, where it can be seen.
      float pfade = near * (1.0 - smoothstep(12.0, 40.0, dist)) * (u_ortho != 0 ? 0.0 : 1.0);
      bool hb = wb > 0.001, hc = wc > 0.001, hd = wd > 0.001;
      if (u_parallax > 0.0 && pfade > 0.01) {
        vec3 V = normalize(u_eye - v_world);
        float vn = max(dot(V, n), 0.2);
        vec3 vt = V - n * dot(V, n);
        vec2 P = -vt.xz / vn * u_parallax * pfade * u_tile;
        const int STEPS = 12;
        float stepd = 1.0 / float(STEPS);
        vec2 tp = t;
        float depth = 0.0;
        vec4 hh = vec4(
          textureGrad(u_layers, vec3(tp, float(a)), dx, dy).a,
          hb ? textureGrad(u_layers, vec3(tp, float(b)), dx, dy).a : 0.0,
          hc ? textureGrad(u_layers, vec3(tp, float(c)), dx, dy).a : 0.0,
          hd ? textureGrad(u_layers, vec3(tp, float(d)), dx, dy).a : 0.0
        );
        vec4 hw = u_height_blend != 0 ? heightBlend(hh, share) : share;
        float surf = 1.0 - dot(hw, hh);
        float before = surf;
        for (int i = 0; i < STEPS && depth < surf; i++) {
          before = surf - depth;
          tp += P * stepd;
          depth += stepd;
          hh = vec4(
            textureGrad(u_layers, vec3(tp, float(a)), dx, dy).a,
            hb ? textureGrad(u_layers, vec3(tp, float(b)), dx, dy).a : 0.0,
            hc ? textureGrad(u_layers, vec3(tp, float(c)), dx, dy).a : 0.0,
            hd ? textureGrad(u_layers, vec3(tp, float(d)), dx, dy).a : 0.0
          );
          hw = u_height_blend != 0 ? heightBlend(hh, share) : share;
          surf = 1.0 - dot(hw, hh);
        }
        // Between the last two steps, where the view went under the relief.
        float after = surf - depth;
        float k = before / max(before - after, 1e-4);
        t = tp - P * stepd * (1.0 - clamp(k, 0.0, 1.0));
      }
      vec4 ra = textureGrad(u_layers, vec3(t, float(a)), dx, dy);
      vec4 rb = hb ? textureGrad(u_layers, vec3(t, float(b)), dx, dy) : vec4(0.0);
      vec4 rc = hc ? textureGrad(u_layers, vec3(t, float(c)), dx, dy) : vec4(0.0);
      vec4 rd = hd ? textureGrad(u_layers, vec3(t, float(d)), dx, dy) : vec4(0.0);
      vec3 ta = ra.rgb, tb = rb.rgb, tc = rc.rgb, td = rd.rgb;
      // Where mask pixels of two surfaces meet, the border follows their relief when heightBlendingMode is on.
      if (u_height_blend != 0 && (hb || hc || hd)) {
        vec4 lift = heightBlend(vec4(ra.a, rb.a, rc.a, rd.a), share);
        wa = lift.x; wb = lift.y; wc = lift.z; wd = lift.w;
      }
      vec3 s = ta / max(avg(a), vec3(0.05)) * wa;
      vec3 raw = ta * wa;
      if (wb > 0.001) { s += tb / max(avg(b), vec3(0.05)) * wb; raw += tb * wb; }
      if (wc > 0.001) { s += tc / max(avg(c), vec3(0.05)) * wc; raw += tc * wc; }
      if (wd > 0.001) { s += td / max(avg(d), vec3(0.05)) * wd; raw += td * wd; }
      // Close up the game shows the surface texture itself, tinted a little by the satellite.
      vec3 tinted = sat * clamp(s, vec3(0.4), vec3(1.6));
      alb = mix(alb, mix(raw, tinted, u_has_sat != 0 ? 0.45 : 0.0), near);
      // Normal maps of the surfaces; their texture runs east and south over the ground.
      vec3 tn_acc = textureGrad(u_layer_normals, vec3(t, float(a)), dx, dy).xyz * wa;
      if (wb > 0.001) tn_acc += textureGrad(u_layer_normals, vec3(t, float(b)), dx, dy).xyz * wb;
      if (wc > 0.001) tn_acc += textureGrad(u_layer_normals, vec3(t, float(c)), dx, dy).xyz * wc;
      if (wd > 0.001) tn_acc += textureGrad(u_layer_normals, vec3(t, float(d)), dx, dy).xyz * wd;
      vec3 tn = tn_acc * 2.0 - 1.0;
      bn = normalize(bn + vec3(tn.x, 0.0, tn.y) * near);
    }
    // Ground the sea reaches is wet and darker (WetFloor), more so under the water.
    if (u_has_sea != 0) {
      float lvl = seaLevel(v_world.xz);
      float reach = u_sea + u_tide + u_waves + 0.25;
      float wet = v_world.y < lvl ? 1.0 : 1.0 - smoothstep(lvl, max(reach, lvl + 0.05), v_world.y);
      wet *= step(lvl - 40.0, v_world.y);
      float dark = clamp(u_wet_floor * 0.48, 0.0, 0.65);
      alb *= mix(1.0, v_world.y < lvl ? 1.0 - dark * 1.45 : 1.0 - dark, wet);
    }
    // Light adds up in linear space, as it does in the game.
    vec3 sky = u_amb * (0.6 + 0.4*n.y);
    vec3 A = pow(sky, vec3(2.2));
    vec3 S = pow(sky + u_sun_col, vec3(2.2)) - A;
    col = pow(pow(alb, vec3(2.2)) * (A + S * max(dot(bn, u_sun), 0.0) * shade), vec3(1.0 / 2.2));
  } else if (u_mode == 1) { // satellite
    col = sat;
  } else if (u_mode == 2) { // mask, hard edges
    col = pal(maskAt(ivec2(floor(uv * u_mask_size))));
  } else if (u_mode == 3) { // hillshade
    col = vec3(0.62) * light;
  } else if (u_mode == 4) { // height
    float t = (v_world.y - u_height_range.x) / max(u_height_range.y - u_height_range.x, 1.0);
    col = ramp(t) * (0.45 + 0.55 * max(dot(n, u_sun), 0.0) / 0.8);
  } else if (u_mode == 5) { // slope (DayZ driveable <20, foot 20-42, impassable >42)
    float s = degrees(acos(clamp(n.y, -1.0, 1.0)));
    col = mix(vec3(0.15,0.52,0.25), vec3(0.92,0.78,0.18), smoothstep(10.0, 20.0, s));
    col = mix(col, vec3(0.88,0.22,0.10), smoothstep(22.0, 42.0, s));
    col = mix(col, vec3(0.45,0.05,0.45), smoothstep(42.0, 55.0, s));
  } else if (u_mode == 6) { // water flow over the shaded hills
    float w = u_has_flow != 0 ? texture(u_flow, v_world.xz / u_world).r : 0.0;
    col = vec3(0.66, 0.62, 0.55) * light;
    col = mix(col, vec3(0.35, 0.62, 0.85), smoothstep(0.35, 0.6, w));
    col = mix(col, vec3(0.05, 0.2, 0.75), smoothstep(0.6, 0.85, w));
  } else { // object density heatmap over shaded hills
    float d = u_has_density != 0 ? texture(u_density, v_world.xz / u_world).r : 0.0;
    col = vec3(0.58, 0.56, 0.52) * light;
    vec3 heat = mix(vec3(0.15, 0.68, 0.30), vec3(0.95, 0.82, 0.15), smoothstep(0.05, 0.55, d));
    heat = mix(heat, vec3(0.92, 0.14, 0.10), smoothstep(0.55, 0.95, d));
    col = mix(col, heat, smoothstep(0.01, 0.12, d) * 0.82);
  }
  if (u_has_loot != 0) {
    float ld = texture(u_loot, v_world.xz / u_world).r;
    vec3 lheat = mix(vec3(0.15, 0.68, 0.30), vec3(0.95, 0.82, 0.15), smoothstep(0.05, 0.55, ld));
    lheat = mix(lheat, vec3(0.92, 0.14, 0.10), smoothstep(0.55, 0.95, ld));
    col = mix(col, lheat, smoothstep(0.01, 0.12, ld) * 0.82);
  }
  // Contours, land grid and tiles.
  if (u_grid.x > 0.0) {
    vec2 g = abs(fract(v_world.xz / u_grid.x - 0.5) - 0.5) / fwidth(v_world.xz / u_grid.x);
    col = mix(col, vec3(0.1,0.15,0.2), (1.0 - clamp(min(g.x,g.y), 0.0, 1.0)) * 0.35);
  }
  if (u_grid.y > 0.0) {
    vec2 g = abs(fract(v_world.xz / u_grid.y - 0.5) - 0.5) / fwidth(v_world.xz / u_grid.y);
    col = mix(col, vec3(1.0,0.7,0.2), (1.0 - clamp(min(g.x,g.y), 0.0, 1.0)) * 0.5);
  }
  if (u_grid.z > 0.0) {
    float l = v_world.y / u_grid.z;
    float g = abs(fract(l - 0.5) - 0.5) / fwidth(l);
    // Lines too close together on screen would only darken the ground.
    col = mix(col, vec3(0.2,0.1,0.05), (1.0 - clamp(g, 0.0, 1.0)) * 0.45 * (1.0 - smoothstep(0.15, 0.5, fwidth(l))));
    float major = abs(fract(l / 5.0 - 0.5) - 0.5) / fwidth(l / 5.0);
    col = mix(col, vec3(0.16,0.07,0.03), (1.0 - clamp(major * 0.6, 0.0, 1.0)) * 0.6 * (1.0 - smoothstep(0.15, 0.5, fwidth(l / 5.0))));
  }
  if (u_brush.z > 0.0) {
    vec2 bv = abs(v_world.xz - u_brush.xy);
    float bd = u_brush_shape == 1 ? max(bv.x, bv.y) : (u_brush_shape == 2 ? bv.x + bv.y : length(bv));
    float px = fwidth(bd) * 1.5;
    float ring = 1.0 - clamp(abs(bd - u_brush.z) / px, 0.0, 1.0);
    float inner = 1.0 - clamp(abs(bd - u_brush.z * (1.0 - u_brush.w)) / px, 0.0, 1.0);
    float fill = bd < u_brush.z ? 0.10 : 0.0;
    col = mix(col, u_brush_color.rgb, max(max(ring, inner * 0.5), fill));
  }
  if (u_ortho == 0 && u_mode <= 1) col = mix(col, FOG, fogFactor(v_world, dist));
  if (u_mode <= 1) col = tone(col * u_exposure);
  o = vec4(col, 1.0);
}"#;

/// Terrain rendered beyond the edges of the map (`OutsideTerrain` in `CfgWorlds`).
const OUTSIDE_VS: &str = r#"#version 330 core
// Positions go to the matrix measured from the camera (see `eye_relative`).
uniform vec3 u_cam;
layout(location=0) in vec2 a_pos;
uniform mat4 u_vp;
uniform sampler2D u_height;
uniform vec2 u_size;
uniform float u_cell, u_world;
uniform int u_outside_synth;
out vec3 v_world;
out vec3 v_normal;
float ohash(vec2 p){ vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float onoise(vec2 p){
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(ohash(i), ohash(i + vec2(1,0)), u.x), mix(ohash(i + vec2(0,1)), ohash(i + vec2(1,1)), u.x), u.y);
}
float ofbm(vec2 p){
  float v = 0.0, a = 0.5;
  for (int i = 0; i < 4; i++) { v += a * onoise(p); p = p * 2.04 + vec2(13.7, 29.1); a *= 0.5; }
  return v;
}
float outsideH(vec2 wxz){
  vec2 edge = clamp(wxz, vec2(0.0), vec2(u_world));
  float eh = texture(u_height, (edge / u_cell + 0.5) / u_size).r;
  if (u_outside_synth == 0) return eh;
  float d = length(wxz - edge);
  float blend = smoothstep(0.0, 500.0, d);
  float hills = (ofbm(wxz * 0.00075) - 0.44) * 90.0 + (ofbm(wxz * 0.0028) - 0.5) * 18.0;
  return eh + hills * blend;
}
void main(){
  vec2 wxz = a_pos * u_world;
  float y = outsideH(wxz);
  float eps = max(u_cell * 2.0, 12.0);
  float hx = outsideH(wxz + vec2(eps, 0.0)) - outsideH(wxz - vec2(eps, 0.0));
  float hz = outsideH(wxz + vec2(0.0, eps)) - outsideH(wxz - vec2(0.0, eps));
  v_normal = normalize(vec3(-hx, 2.0 * eps, -hz));
  v_world = vec3(wxz.x, y, wxz.y);
  gl_Position = u_vp * vec4(v_world - u_cam, 1.0);
}"#;

const OUTSIDE_FS: &str = r#"#version 330 core
in vec3 v_world;
in vec3 v_normal;
out vec4 o;
uniform vec3 u_eye, u_sun, u_sun_col, u_amb;
uniform float u_exposure, u_world, u_tile, u_surface_range, u_full_detail_dist;
uniform float u_sea, u_time, u_wet_floor;
uniform int u_has_sea, u_ortho, u_mode;
uniform sampler2D u_outside_sat, u_outside_tex, u_outside_nopx;
uniform int u_has_outside_sat, u_has_outside_tex, u_has_outside_nopx;
//FOG
//SEA
vec3 tone(vec3 c){
  vec3 over = max(c - vec3(0.7), vec3(0.0));
  return min(c, vec3(0.7)) + 0.3 * (vec3(1.0) - exp(-over / 0.3));
}
const vec3 FOG = vec3(0.73, 0.79, 0.86);
void main(){
  vec3 n = normalize(v_normal);
  float dist = distance(v_world, u_eye);
  vec2 sat_uv = v_world.xz / max(u_world * 0.5, 512.0);
  vec3 sat = u_has_outside_sat != 0 ? texture(u_outside_sat, sat_uv).rgb : vec3(0.28, 0.33, 0.22);
  vec3 alb = sat;
  vec3 bn = n;
  if (u_mode == 0) {
    float near = 1.0 - smoothstep(u_ortho != 0 ? 0.0 : u_full_detail_dist, u_ortho != 0 ? u_surface_range * 3.7 : u_surface_range, dist);
    if (near > 0.002 && u_has_outside_tex != 0) {
      vec2 t = v_world.xz * u_tile;
      vec3 dt = texture(u_outside_tex, t).rgb;
      alb = mix(sat, mix(dt, sat * clamp(dt * 2.0, vec3(0.4), vec3(1.6)), 0.45), near);
      if (u_has_outside_nopx != 0) {
        vec3 tn = texture(u_outside_nopx, t).xyz * 2.0 - 1.0;
        bn = normalize(n + vec3(tn.x, 0.0, tn.y) * near);
      }
    }
    if (u_has_sea != 0) {
      float lvl = seaLevel(v_world.xz);
      float reach = u_sea + u_tide + u_waves + 0.25;
      float wet = v_world.y < lvl ? 1.0 : 1.0 - smoothstep(lvl, max(reach, lvl + 0.05), v_world.y);
      wet *= step(lvl - 40.0, v_world.y);
      float dark = clamp(u_wet_floor * 0.48, 0.0, 0.65);
      alb *= mix(1.0, v_world.y < lvl ? 1.0 - dark * 1.45 : 1.0 - dark, wet);
    }
    vec3 sky = u_amb * (0.6 + 0.4 * n.y);
    vec3 A = pow(sky, vec3(2.2));
    vec3 S = pow(sky + u_sun_col, vec3(2.2)) - A;
    vec3 col = pow(pow(alb, vec3(2.2)) * (A + S * max(dot(bn, u_sun), 0.0)), vec3(1.0 / 2.2));
    if (u_ortho == 0) col = mix(col, FOG, fogFactor(v_world, dist));
    o = vec4(tone(col * u_exposure), 1.0);
  } else {
    vec3 col = sat;
    if (u_ortho == 0) col = mix(col, FOG, fogFactor(v_world, dist));
    o = vec4(tone(col * u_exposure), 1.0);
  }
}"#;

const WATER_VS: &str = r#"#version 330 core
// Positions go to the matrix measured from the camera (see `eye_relative`).
uniform vec3 u_cam;
layout(location=0) in vec2 a_pos;
uniform mat4 u_vp; uniform vec4 u_area; uniform float u_sea, u_cell;
uniform vec3 u_eye; uniform vec2 u_size; uniform sampler2D u_height;
uniform float u_time;
//SEA
out vec3 v_world;
void main(){
  // Grid packed round the camera, thinning out to the horizon.
  vec2 q = a_pos * 2.0 - 1.0;
  vec2 p = u_eye.xz + q * abs(q) * abs(q) * u_area.z;
  v_world = vec3(p.x, seaLevel(p), p.y);
  gl_Position = u_vp * vec4(v_world - u_cam, 1.0);
  // Far away the surface and the sea bed under it would fight over the same depth.
  gl_Position.z -= gl_Position.w * 0.0004 * smoothstep(200.0, 2500.0, distance(p, u_eye.xz));
}"#;

const WATER_FS: &str = r#"#version 330 core
in vec3 v_world; out vec4 o;
uniform vec3 u_eye, u_sun, u_sun_col, u_amb; uniform float u_exposure, u_sea, u_cell;
uniform vec2 u_size; uniform sampler2D u_height;
uniform vec3 u_water_color;
uniform float u_water_extinct, u_foam_power, u_water_norm_pow;
//FOG
//WATER
//SEA
void main(){
  vec2 uv = (v_world.xz / u_cell + 0.5) / u_size;
  bool on = uv.x > 0.0 && uv.y > 0.0 && uv.x < 1.0 && uv.y < 1.0;
  float depth = on ? v_world.y - texture(u_height, uv).r : 100.0;
  if (depth < -0.05) discard;
  // Foam where the water runs out over the shore, thickest where it is rising.
  vec2 w = v_world.xz;
  float lace = vnoise(w * 0.9 + vec2(u_time * 0.05, 0.0)) * 0.6 + vnoise(w * 2.7 - vec2(0.0, u_time * 0.08)) * 0.4;
  float rising = 0.5 + 0.5 * cos(u_time * 0.70 - dot(w, vec2(0.0314, 0.0236)));
  float edge = 1.0 - smoothstep(0.0, 0.18 + 0.25 * rising, depth);
  float band = (1.0 - smoothstep(0.1, 0.9, depth)) * smoothstep(0.5, 0.8, lace);
  float foam = clamp(edge * smoothstep(0.25, 0.6, lace) + band * 0.6, 0.0, 1.0) * u_foam_power * step(0.0, u_waves + 0.001);
  o = shadeWater(v_world, depth, foam, u_water_extinct, u_water_color, clamp(u_water_norm_pow / 0.1, 0.1, 4.0), vec2(0.0));
}"#;

const MESH_VS: &str = r#"#version 330 core
// Positions go to the matrix measured from the camera (see `eye_relative`).
uniform vec3 u_cam;
layout(location=0) in vec3 a_pos;
layout(location=1) in vec3 a_normal;
layout(location=2) in vec2 a_uv;
layout(location=7) in vec2 a_uv2;
layout(location=3) in vec4 i_r0;
layout(location=4) in vec4 i_r1;
layout(location=5) in vec4 i_r2;
layout(location=6) in vec4 i_tint;
uniform mat4 u_vp;
uniform int u_conform;
uniform float u_decal_lift;
uniform sampler2D u_height;
uniform vec2 u_size;
uniform float u_cell;
uniform float u_clip_y;
// Per-model pond look: rgb = body tint, a = clarity (m); fx = (wave strength, overlay texture blend).
uniform vec4 u_pond_body;
uniform vec2 u_pond_fx;
uniform vec3 u_eye;
out vec3 v_n; out vec2 v_uv; out vec2 v_uv2; out vec3 v_world; out vec3 v_round; flat out vec4 v_tint;
flat out vec3 v_flow;
void main(){
  vec4 p = vec4(a_pos, 1.0);
  // A river model runs along its length: downstream is the way it tilts down, and where it
  // lies level, the way the generator lays it, from its start to its end.
  vec3 len = vec3(i_r0.z, i_r1.z, i_r2.z);
  float lz = max(length(len), 1e-4);
  vec3 dir = len / lz;
  float down = dir.y > 0.002 ? -1.0 : 1.0;
  vec2 fd = normalize(dir.xz + vec2(1e-5)) * down;
  // Faster where it falls more.
  v_flow = vec3(fd, clamp(0.55 + abs(dir.y) * 25.0, 0.55, 2.5));
  v_world = vec3(dot(i_r0, p), dot(i_r1, p), dot(i_r2, p));
  if (u_conform != 0) {
    float ground = texture(u_height, (v_world.xz / u_cell + 0.5) / u_size).r;
    // Decals lie on the ground whatever tilt the object was given: only their own height
    // above their origin is kept. Road parts keep the slope they were laid with.
    // A decal raised above the ground stays raised; at the same height the smaller lies on top.
    float raised = max(i_r1.w - texture(u_height, (vec2(i_r0.w, i_r2.w) / u_cell + 0.5) / u_size).r, 0.0);
    float above = u_conform == 2 ? a_pos.y * length(vec3(i_r0.y, i_r1.y, i_r2.y)) + raised + u_decal_lift : v_world.y - i_r1.w;
    v_world.y = ground + above + 0.05 + distance(v_world, u_eye) * 0.0008;
  }
  vec4 n = vec4(a_normal, 0.0);
  v_n = normalize(vec3(dot(i_r0, n), dot(i_r1, n), dot(i_r2, n)));
  // A crown is lit as one rounded mass: outwards from the trunk and up.
  vec3 r = vec3(a_pos.x, 0.0, a_pos.z);
  vec4 s = vec4(normalize(vec3(r.x, length(r) * 0.55 + 0.35, r.z)), 0.0);
  v_round = vec3(dot(i_r0, s), dot(i_r1, s), dot(i_r2, s));
  v_uv = a_uv; v_uv2 = a_uv2; v_tint = i_tint;
  gl_Position = u_vp * vec4(v_world - u_cam, 1.0);
}"#;

const MESH_FS: &str = r#"#version 330 core
in vec3 v_n; in vec2 v_uv; in vec2 v_uv2; in vec3 v_world; in vec3 v_round; flat in vec4 v_tint;
flat in vec3 v_flow;
out vec4 o;
uniform sampler2D u_tex, u_m1, u_m2, u_m3, u_m4, u_m5, u_m6, u_m7, u_m8, u_m9, u_m10, u_m11, u_m12, u_m13, u_m14;
uniform vec4 u_xf[15];
uniform vec3 u_xo[15];
uniform int u_textured, u_mode;
// A top view looks straight down everywhere, not from one point above.
uniform int u_ortho;
uniform vec3 u_eye, u_sun, u_sun_col, u_amb;
uniform float u_alpha, u_exposure, u_bias, u_f0;
// Material colours: emissive, ambient, diffuse, forced diffuse, specular.
uniform vec3 u_mc[5];
uniform float u_power, u_cut;
// Multi layer laid over upward faces: layer, cosine where it starts, cosine where it is full.
uniform vec3 u_top;
uniform int u_decal;
uniform sampler2DShadow u_shadow;
uniform mat4 u_light;
uniform int u_has_shadow;
uniform sampler2D u_height;
uniform vec2 u_size;
uniform float u_cell;
uniform float u_clip_y;
// Per-model pond look: rgb = body tint, a = clarity (m); fx = (wave strength, overlay texture blend).
uniform vec4 u_pond_body;
uniform vec2 u_pond_fx;

// Channels a compressed texture stores upside down, per slot.
uniform vec4 u_inv[15];
vec2 UV(int i){
  vec2 b = mod(u_xo[i].z, 2.0) > 0.5 ? v_uv2 : v_uv;
  return vec2(u_xf[i].x * b.x + u_xf[i].z * b.y + u_xo[i].x, u_xf[i].y * b.x + u_xf[i].w * b.y + u_xo[i].y);
}
vec4 inv(vec4 v, int i){ return mix(v, vec4(1.0) - v, u_inv[i]); }
vec4 T(sampler2D s, int i){ return inv(texture(s, UV(i)), i); }
// Tangent frame from screen derivatives, so meshes need no stored tangents.
vec3 bump(vec3 N, vec3 m, vec2 uv){
  vec3 p1 = dFdx(v_world), p2 = dFdy(v_world);
  vec2 a = dFdx(uv), b = dFdy(uv);
  vec3 r1 = cross(p2, N), r2 = cross(N, p1);
  vec3 T = r1 * a.x + r2 * b.x;
  vec3 B = r1 * a.y + r2 * b.y;
  float k = max(dot(T, T), dot(B, B));
  if (k <= 0.0) return N;
  k = 1.0 / sqrt(k);
  return normalize(T * k * m.x + B * k * m.y + N * m.z);
}
vec3 tone(vec3 c){
  // Linear up to 0.7, then a soft shoulder so bright surfaces keep their detail.
  vec3 over = max(c - vec3(0.7), vec3(0.0));
  return min(c, vec3(0.7)) + 0.3 * (vec3(1.0) - exp(-over / 0.3));
}
// Colour textures are stored for the screen; light is added up in linear space, as in the game.
vec3 lin(vec3 c){ return pow(max(c, vec3(0.0)), vec3(2.2)); }
float shadow(vec3 n){
  if (u_has_shadow == 0) return 1.0;
  vec4 q = u_light * vec4(v_world + n * 0.15, 1.0);
  vec3 p = q.xyz * 0.5 + 0.5;
  vec2 edge = min(p.xy, 1.0 - p.xy);
  if (min(edge.x, edge.y) <= 0.0) return 1.0;
  float t = 1.0 / 4096.0, s = 0.0;
  for (int i = 0; i < 4; i++) {
    vec2 d = vec2((i & 1) * 2 - 1, (i & 2) - 1) * t;
    s += texture(u_shadow, vec3(p.xy + d, p.z - u_bias * 1.25));
  }
  return mix(1.0, s * 0.25, smoothstep(0.0, 0.08, min(edge.x, edge.y)));
}
//FOG
//WATER
void main(){
  if (v_world.y > u_clip_y) discard;
  if (u_mode == 3) {
    // Rivers and ponds: how deep the water is over the ground under it.
    float depth = v_world.y - texture(u_height, (v_world.xz / u_cell + 0.5) / u_size).r;
    // The current (WaterStreamMap): streaks drawn out along the flow and carried with it.
    vec2 fd = v_flow.xy, fc = vec2(-fd.y, fd.x);
    float px = max(length(fwidth(v_world.xz)), 1e-3);
    float fade = 1.0 - smoothstep(0.08, 0.5, px);
    vec2 sg = vec2(0.0);
    float streak = 0.0;
    if (fade > 0.0) {
      float speed = v_flow.z;
      // Two layers moving at different speeds, so the pattern does not just slide as one.
      for (int i = 0; i < 2; i++) {
        float sc = i == 0 ? 1.0 : 2.3;
        float sp = speed * (i == 0 ? 1.0 : 1.35);
        vec2 q = vec2(dot(v_world.xz, fd) - u_time * sp, dot(v_world.xz, fc)) * vec2(0.45, 1.6) * sc;
        float e = 0.05;
        float h0 = vnoise(q), hx = vnoise(q + vec2(e, 0.0)), hy = vnoise(q + vec2(0.0, e));
        // From the pattern's own coordinates back to the ground.
        vec2 d = vec2((hx - h0) / e * 0.45 * sc, (hy - h0) / e * 1.6 * sc) * (i == 0 ? 0.09 : 0.045);
        sg += fd * d.x + fc * d.y;
        streak += h0 * (i == 0 ? 0.65 : 0.35);
      }
      sg *= fade;
    }
    float foam = smoothstep(0.72, 0.95, streak) * 0.12 * fade * smoothstep(0.6, 1.5, v_flow.z);
    float wave = u_pond_fx.x;
    vec4 wcol = shadeWater(v_world, max(depth, 0.3), foam, max(u_pond_body.a, 0.1), u_pond_body.rgb, wave, sg * step(0.01, wave));
    if (u_pond_fx.y > 0.001 && u_textured != 0) {
      vec4 wt = texture(u_tex, v_world.xz / 18.0);
      vec3 lightc = u_amb + u_sun_col * max(u_sun.y, 0.0);
      vec3 tc = lin(wt.rgb) * lightc * u_exposure;
      float k = wave < 0.01 ? u_pond_fx.y : u_pond_fx.y * clamp(wt.a, 0.0, 1.0);
      wcol.rgb = mix(wcol.rgb, tc, k);
      wcol.a = mix(wcol.a, 1.0, k);
    }
    o = wcol;
    return;
  }
  float dist = distance(v_world, u_eye);
  float cut = u_decal != 0 ? 0.02 : (u_cut > 0.0 ? u_cut : mix(0.42, 0.1, clamp(dist / 350.0, 0.0, 1.0)));
  vec3 G = normalize(v_n);
  vec3 N = G;
  vec3 V = u_ortho != 0 ? vec3(0.0, 1.0, 0.0) : normalize(u_eye - v_world);
  vec4 c = vec4(0.62,0.62,0.6,1.0);
  // From the SMDI map: green the specular strength, blue the smoothness, which sets how sharp
  // the highlight is (with the material's specular power) and how clearly the surface mirrors.
  float ao = 1.0, shade = 1.0, gloss = 32.0, smoothness = 0.5;
  vec3 spec = vec3(0.0), kE = vec3(0.0), kA = vec3(1.0), kD = vec3(1.0), kF = vec3(0.0);
  // Faces without a material and foliage are lit from both sides.
  bool lit_sides = u_mode != 0 && u_mode != 4;
  if (lit_sides && dot(N, V) < 0.0) N = -N;
  if (u_mode != 0) { kE = u_mc[0]; kA = u_mc[1]; kD = u_mc[2]; kF = u_mc[3]; }
  if (u_mode == 1) {
    c = T(u_tex, 0);
    if (c.a < cut) discard;
    // The macro map shades the colour around mid grey, as far as its alpha says: the folds of
    // a curtain, the dirt of a wall.
    vec4 mc = T(u_m3, 3);
    c.rgb = lin(c.rgb) * mix(vec3(1.0), mc.rgb * 2.0, mc.a);
    c.rgb *= T(u_m2, 2).rgb * 2.0;
    // Green of the ambient map shades the sky light, blue the sun light.
    vec4 as = T(u_m4, 4);
    ao = as.g; shade = as.b;
    vec4 s = T(u_m5, 5);
    spec = u_mc[4] * s.g;
    gloss = max(u_power * s.b, 1.0);
    smoothness = s.b;
    N = bump(N, T(u_m1, 1).xyz * 2.0 - 1.0, UV(1));
  } else if (u_mode == 2) {
    vec4 m = T(u_m4, 4);
    // The layers are laid one over another as the game does: red lays layer 1 over the base,
    // green layer 2 over that, blue layer 3 over all. Masks whose channels overlap (red and
    // green together on the walls of a police station) stay as bright as their layers.
    vec4 w = vec4((1.0 - m.r) * (1.0 - m.g) * (1.0 - m.b), m.r * (1.0 - m.g) * (1.0 - m.b), m.g * (1.0 - m.b), m.b);
    if (u_top.x >= 0.0) {
      vec4 only = vec4(equal(vec4(u_top.x), vec4(0.0, 1.0, 2.0, 3.0)));
      w = mix(w, only, smoothstep(u_top.z, u_top.y, G.y));
    }
    float base = w.x; m.rgb = w.yzw;
    // Skip texture fetches for inactive Multi layers (most building pixels use 1-2 of the 4 layers).
    bool b0 = base > 0.001, b1 = m.r > 0.001, b2 = m.g > 0.001, b3 = m.b > 0.001;
    vec4 d0 = b0 ? T(u_m11, 11) : vec4(0.5, 0.0, 0.0, 1.0);
    vec4 d1 = b1 ? T(u_m12, 12) : vec4(0.5, 0.0, 0.0, 1.0);
    vec4 d2 = b2 ? T(u_m13, 13) : vec4(0.5, 0.0, 0.0, 1.0);
    vec4 d3 = b3 ? T(u_m14, 14) : vec4(0.5, 0.0, 0.0, 1.0);
    // A plain specular map in a detail slot has no detail pattern in its red.
    if (u_xo[11].z > 1.5) d0.r = 0.5;
    if (u_xo[12].z > 1.5) d1.r = 0.5;
    if (u_xo[13].z > 1.5) d2.r = 0.5;
    if (u_xo[14].z > 1.5) d3.r = 0.5;
    // Red of dtsmdi is detail around mid grey, green specular, blue gloss.
    vec4 mc = T(u_m5, 5);
    c.rgb = vec3(0.0);
    if (b0) c.rgb += lin(T(u_tex, 0).rgb) * d0.r * 2.0 * base;
    if (b1) c.rgb += lin(T(u_m1, 1).rgb) * d1.r * 2.0 * m.r;
    if (b2) c.rgb += lin(T(u_m2, 2).rgb) * d2.r * 2.0 * m.g;
    if (b3) c.rgb += lin(T(u_m3, 3).rgb) * d3.r * 2.0 * m.b;
    // The macro map shades all the layers around mid grey, as far as its alpha says: it turns
    // plain boards dark, lifts the brick of a wall and lays rust over the paint of a car.
    c.rgb *= mix(vec3(1.0), mc.rgb * 2.0, mc.a);
    c.a = 1.0;
    spec = u_mc[4] * (d0.g * base + d1.g * m.r + d2.g * m.g + d3.g * m.b);
    smoothness = d0.b * base + d1.b * m.r + d2.b * m.g + d3.b * m.b;
    gloss = max(u_power * smoothness, 1.0);
    vec4 as = T(u_m6, 6);
    ao = as.g; shade = as.b;
    vec3 n_acc = vec3(0.0);
    if (b0) n_acc += T(u_m7, 7).xyz * base;
    if (b1) n_acc += T(u_m8, 8).xyz * m.r;
    if (b2) n_acc += T(u_m9, 9).xyz * m.g;
    if (b3) n_acc += T(u_m10, 10).xyz * m.b;
    vec3 n = n_acc * 2.0 - 1.0;
    N = bump(N, n, UV(0));
  } else if (u_mode == 4) {
    c = T(u_tex, 0);
    if (c.a < cut) discard;
    // The macro map tints the crown, as the autumn colours of a birch, but does not brighten it:
    // that of a spruce is nearly white. Its alpha is the shade inside the crown.
    vec4 mc = T(u_m3, 3);
    c.rgb = lin(c.rgb) * min(mc.rgb * 2.0, vec3(1.0));
    ao = 0.55 + 0.45 * mc.a;
    if (v_tint.a < 0.0) {
      // Grass takes the colour of the ground it stands on, as far as the setting says.
      float l = dot(c.rgb, vec3(0.3, 0.5, 0.2));
      c.rgb = mix(c.rgb, lin(v_tint.rgb) * clamp(l / 0.12, 0.5, 1.8), -v_tint.a);
      N = normalize(mix(N, vec3(0.0, 1.0, 0.0), 0.8));
    } else {
      N = normalize(mix(N, normalize(v_round), 0.3));
    }
    N = bump(N, T(u_m1, 1).xyz * 2.0 - 1.0, UV(1));
  } else if (u_mode == 6) {
    c = T(u_tex, 0);
    if (c.a < cut) discard;
    c.rgb = lin(c.rgb) * min(T(u_m3, 3).rgb * 2.0, vec3(1.0));
    N = bump(N, T(u_m1, 1).xyz * 2.0 - 1.0, UV(1));
  } else if (u_mode == 5) {
    c = T(u_tex, 0);
    c.rgb = lin(c.rgb);
    spec = max(u_mc[4], vec3(0.25));
    gloss = max(u_power, 48.0);
    smoothness = 1.0;
  } else if (u_textured != 0) {
    c = inv(texture(u_tex, v_uv), 0);
    if (c.a < cut) discard;
    c.rgb = lin(c.rgb);
  } else if (v_tint.a > 0.0 && v_tint.a < 0.99) {
    c.rgb = lin(v_tint.rgb);
  } else {
    c.rgb = lin(c.rgb);
  }
  float ndl = lit_sides ? max(dot(N, u_sun), 0.0) : abs(dot(N, u_sun));
  // Foliage is too sparse to shadow itself the way solid surfaces do.
  float sh = lit_sides ? shadow(N) : mix(1.0, shadow(vec3(0.0, 1.0, 0.0)), 0.3);
  if (u_mode == 4) {
    // Leaves: a soft edge between light and shade, and sun glowing through from behind.
    float d = dot(N, u_sun);
    ndl = max((d + 0.35) / 1.35, 0.0) + 0.3 * max(-d, 0.0) * (0.4 + 0.6 * pow(max(dot(V, -u_sun), 0.0), 2.0));
    sh = mix(1.0, shadow(u_sun * 3.0), 0.8);
  }
  // The two ends of the old screen-space sum, sky only and sky with full sun, stay where they were.
  vec3 sky = u_amb * (lit_sides ? 1.0 : 0.75);
  vec3 A = lin(sky);
  vec3 S = lin(sky + u_sun_col * 0.92) - A;
  vec3 lit = c.rgb * (A * ao * kA + S * (kD * ndl * sh * shade + kF * (0.4 + 0.6 * sh)) + kE);
  float alpha = u_decal != 0 ? c.a : u_alpha;
  float strength = max(spec.r, max(spec.g, spec.b));
  if (strength > 0.0) {
    vec3 H = normalize(V + u_sun);
    // A sharp highlight is small and bright, a blurred one wide and dim: the light it gives
    // back stays about the same, so matte cloth and wood no longer shine like plastic.
    float focus = clamp((gloss + 2.0) / 16.0, 0.08, 4.0);
    lit += S * spec * focus * pow(max(dot(N, H), 0.0), gloss) * sh * step(0.0, dot(N, u_sun));
    float f = u_f0 + (1.0 - u_f0) * pow(1.0 - max(dot(N, V), 0.0), 5.0);
    // Rough surfaces mirror the sky blurred and faint, smooth ones clearly.
    float sm = clamp(smoothness, 0.0, 1.0);
    vec3 env = lin(environment(normalize(mix(reflect(-V, N), N, (1.0 - sm) * 0.6))));
    if (u_mode == 5) {
      // Glass shows what is behind it head on and the sky at a slant.
      lit = mix(lit, env, f);
      alpha = max(c.a, f);
    } else {
      // Weathered surfaces mirror dimly and take on their own colour.
      lit += env * mix(vec3(1.0), c.rgb * 2.0, 0.6) * min(f, 0.6) * min(strength, 1.0) * 0.4 * ao * (0.15 + 0.85 * sm * sm);
    }
  }
  if (v_tint.a >= 0.99) lit = mix(lit, lin(v_tint.rgb), 0.55);
  // Fog is laid over the colour as it is shown, as on the ground, so things in the distance
  // fade at the same rate as the ground they stand on and do not turn white first.
  vec3 shown = mix(pow(lit, vec3(1.0 / 2.2)), vec3(0.73,0.79,0.86), fogFactor(v_world, dist));
  o = vec4(tone(shown * u_exposure), v_tint.a >= 0.99 ? 1.0 : alpha);
}"#;

const SKY_VS: &str = r#"#version 330 core
layout(location=0) in vec2 a_pos;
out vec2 v;
void main(){ v = a_pos * 2.0 - 1.0; gl_Position = vec4(v, 1.0, 1.0); }"#;

const SKY_FS: &str = r#"#version 330 core
in vec2 v; out vec4 o;
uniform vec3 u_f, u_r, u_u, u_sun; uniform vec2 u_t; uniform float u_exposure, u_time;
uniform float u_stars, u_overcast;
uniform sampler2D u_atmo_tex, u_env_tex;
uniform int u_has_atmo, u_has_env;
float hash(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p){
  vec2 i = floor(p), f = fract(p);
  f = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
float fbm(vec2 p){
  float v = 0.0, a = 0.5;
  for (int i = 0; i < 5; i++) { v += a * noise(p); p = p * 2.03 + vec2(17.0, 9.0); a *= 0.5; }
  return v;
}
void main(){
  vec3 d = normalize(u_f + u_r * v.x * u_t.x + u_u * v.y * u_t.y);
  float h = clamp(d.y, -0.05, 1.0);
  vec3 c = mix(vec3(0.73,0.79,0.86), vec3(0.38,0.53,0.74), pow(max(h, 0.0), 0.55));
  float day = smoothstep(-0.12, 0.3, u_sun.y);
  if (u_has_atmo != 0 && d.y >= -0.05) {
    vec2 auv = vec2(atan(d.x, d.z) / 6.2831853 + 0.5, 1.0 - clamp(asin(clamp(d.y, 0.0, 1.0)) / 1.5707963, 0.0, 1.0));
    vec3 atmo = texture(u_atmo_tex, auv).rgb;
    c = mix(c, atmo, 0.72 * smoothstep(-0.05, 0.15, d.y));
  } else if (u_has_env != 0 && d.y >= -0.05) {
    vec2 euv = vec2(atan(d.x, d.z) / 6.2831853 + 0.5, 0.5 - asin(clamp(d.y, -1.0, 1.0)) / 3.14159265);
    c = mix(c, texture(u_env_tex, euv).rgb, 0.55);
  }
  c = mix(vec3(0.09,0.11,0.2), c, day);
  // Warm band near the horizon when the sun is low.
  c = mix(c, vec3(0.95,0.6,0.38), (1.0 - smoothstep(0.0, 0.45, u_sun.y)) * smoothstep(0.35, 0.0, abs(h)) * 0.55 * smoothstep(-0.1, 0.05, u_sun.y));
  // High thin cloud, drifting slowly and thinning out towards the horizon haze.
  float cloud_mask = 0.0;
  if (d.y > 0.0) {
    vec2 q = d.xz / (d.y + 0.12) * 0.9 + vec2(u_time * 0.004, u_time * 0.0015);
    float thr = mix(0.42, 0.18, clamp(u_overcast, 0.0, 1.0));
    float cover = smoothstep(thr, thr + 0.36, fbm(q * vec2(1.0, 2.2)) * 0.75 + fbm(q * 3.1) * 0.25);
    vec3 cloud = mix(vec3(0.62, 0.66, 0.72), vec3(0.95, 0.96, 0.97), day) * (0.8 + 0.2 * max(u_sun.y, 0.0));
    cloud_mask = cover * mix(0.7, 0.92, clamp(u_overcast, 0.0, 1.0)) * smoothstep(0.0, 0.22, d.y);
    c = mix(c, cloud, cloud_mask);
  }
  // Night stars scaled by `starsIntensity`.
  float night = 1.0 - smoothstep(-0.14, 0.06, u_sun.y);
  if (u_stars > 0.001 && night > 0.01 && d.y > 0.02) {
    vec2 sc = floor((d.xz / (d.y + 0.25)) * 180.0);
    float r1 = hash(sc);
    float r2 = hash(sc + vec2(41.3, 19.7));
    float star = step(0.9945, r1) * (0.4 + 0.6 * r2);
    c += vec3(0.88, 0.92, 1.0) * star * u_stars * 3.2 * night * (1.0 - cloud_mask) * smoothstep(0.02, 0.25, d.y);
  }
  float s = max(dot(d, u_sun), 0.0);
  c += vec3(1.0,0.9,0.75) * (pow(s, 400.0) * 1.2 + pow(s, 12.0) * 0.08) * (1.0 - cloud_mask * 0.85);
  o = vec4(c * u_exposure, 1.0);
}"#;

/// Ambient occlusion from the depth buffer, worked out per pixel of the view into a texture of
/// its own: red is the shade, green the distance from the eye, for the blur that follows.
const AO_FS: &str = r#"#version 330 core
in vec2 v; out vec4 o;
uniform sampler2D u_depth;
// Clip space to positions relative to the eye, and back.
uniform mat4 u_inv, u_proj;
uniform vec2 u_texel;
uniform int u_ao;
vec3 posAt(vec2 uv){
  vec4 p = u_inv * vec4(uv * 2.0 - 1.0, texture(u_depth, uv).r * 2.0 - 1.0, 1.0);
  return p.xyz / p.w;
}
// The samples of each pixel are turned by one of 16 steps in a 4 x 4 tile, which the blur
// over 4 x 4 pixels evens out, so no pattern of noise is left on the screen.
const float TURN[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
void main(){
  vec2 uv = v * 0.5 + 0.5;
  if (texture(u_depth, uv).r >= 1.0) { o = vec4(0.0, 1.0e4, 0.0, 1.0); return; }
  vec3 p = posAt(uv);
  float dist = length(p);
  float fade = 1.0 - smoothstep(110.0, 200.0, dist);
  if (fade <= 0.0) { o = vec4(0.0, dist, 0.0, 1.0); return; }
  // The surface normal from the nearer neighbour on each axis, to stay off edges.
  vec3 px = posAt(uv + vec2(u_texel.x, 0.0)) - p, nx = p - posAt(uv - vec2(u_texel.x, 0.0));
  vec3 py = posAt(uv + vec2(0.0, u_texel.y)) - p, ny = p - posAt(uv - vec2(0.0, u_texel.y));
  vec3 n = normalize(cross(dot(px, px) < dot(nx, nx) ? px : nx, dot(py, py) < dot(ny, ny) ? py : ny));
  if (dot(n, p) > 0.0) n = -n;
  vec3 t = normalize(cross(n, abs(n.y) < 0.9 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
  vec3 b = cross(n, t);
  float radius = clamp(dist * 0.06, 0.25, 1.5);
  ivec2 cell = ivec2(gl_FragCoord.xy) & 3;
  float step16 = TURN[cell.y * 4 + cell.x];
  float turn = (step16 + 0.5) * (6.2832 / 16.0);
  float shift = fract(step16 * 0.618034);
  float occ = 0.0;
  for (int i = 0; i < u_ao; i++) {
    float k = (float(i) + shift) / float(u_ao);
    float a = turn + float(i) * 2.39996;
    vec3 dir = (t * cos(a) + b * sin(a)) * sqrt(k) + n * sqrt(1.0 - k * 0.85);
    vec3 s = p + dir * radius * mix(0.25, 1.0, k);
    vec4 q = u_proj * vec4(s, 1.0);
    vec2 suv = q.xy / q.w * 0.5 + 0.5;
    if (q.w <= 0.0 || suv.x < 0.0 || suv.y < 0.0 || suv.x > 1.0 || suv.y > 1.0) continue;
    // What is seen there shades the pixel as far as it rises above the surface. A point of
    // the same flat surface lies in its plane, wherever the depth is read, so a wall seen at
    // a slant does not shade itself.
    vec3 w = posAt(suv) - p;
    float l = length(w);
    if (l < 1e-3) continue;
    occ += clamp((dot(w, n) / l - 0.15) / 0.85, 0.0, 1.0) * (1.0 - smoothstep(radius, radius * 2.0, l));
  }
  o = vec4(min(fade * 1.4 * occ / float(u_ao), 1.0), dist, 0.0, 1.0);
}"#;

/// Blurred ambient occlusion and edge smoothing, drawn over the finished view.
const POST_FS: &str = r#"#version 330 core
in vec2 v; out vec4 o;
uniform sampler2D u_color, u_occl;
uniform vec2 u_texel, u_otexel;
uniform int u_ao, u_fxaa;
uniform float u_ao_strength;
float luma(vec3 c){ return dot(c, vec3(0.299, 0.587, 0.114)); }
vec3 fxaa(vec2 uv){
  vec3 m = texture(u_color, uv).rgb;
  float lnw = luma(texture(u_color, uv + vec2(-1.0, -1.0) * u_texel).rgb), lne = luma(texture(u_color, uv + vec2(1.0, -1.0) * u_texel).rgb);
  float lsw = luma(texture(u_color, uv + vec2(-1.0, 1.0) * u_texel).rgb), lse = luma(texture(u_color, uv + vec2(1.0, 1.0) * u_texel).rgb);
  float lm = luma(m);
  float lo = min(lm, min(min(lnw, lne), min(lsw, lse))), hi = max(lm, max(max(lnw, lne), max(lsw, lse)));
  if (hi - lo < max(0.03, hi * 0.125)) return m;
  vec2 dir = vec2(-((lnw + lne) - (lsw + lse)), (lnw + lsw) - (lne + lse));
  float reduce = max((lnw + lne + lsw + lse) * 0.03125, 0.0078125);
  dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + reduce), -8.0, 8.0) * u_texel;
  vec3 a = 0.5 * (texture(u_color, uv + dir * (1.0 / 3.0 - 0.5)).rgb + texture(u_color, uv + dir * (2.0 / 3.0 - 0.5)).rgb);
  vec3 b = a * 0.5 + 0.25 * (texture(u_color, uv - dir * 0.5).rgb + texture(u_color, uv + dir * 0.5).rgb);
  float lb = luma(b);
  return (lb < lo || lb > hi) ? a : b;
}
void main(){
  vec2 uv = v * 0.5 + 0.5;
  vec3 col = u_fxaa != 0 ? fxaa(uv) : texture(u_color, uv).rgb;
  if (u_ao > 0) {
    vec2 c = texture(u_occl, uv).rg;
    if (c.g < 1.0e3) {
      // The shade of the 4 x 4 pixels around, those at about the same distance only, so it
      // does not run over the edges of things.
      float tol = 0.04 * c.g + 0.05, sum = 0.0, weight = 0.0;
      for (int y = -2; y < 2; y++) {
        for (int x = -2; x < 2; x++) {
          vec2 s = texture(u_occl, uv + vec2(float(x), float(y)) * u_otexel).rg;
          float w = max(1.0 - abs(s.g - c.g) / tol, 0.0);
          sum += s.r * w;
          weight += w;
        }
      }
      col *= 1.0 - u_ao_strength * sum / max(weight, 1e-3);
    }
  }
  o = vec4(col, 1.0);
}"#;

const IMPOSTOR_VS: &str = r#"#version 330 core
// Positions go to the matrix measured from the camera (see `eye_relative`).
uniform vec3 u_cam;
layout(location=0) in vec2 a_pos;
layout(location=1) in vec4 i_pos;
layout(location=2) in vec4 i_fit;
uniform mat4 u_vp; uniform vec3 u_right;
out vec3 v_uv; out vec3 v_world;
void main(){
  float s = i_pos.w;
  vec2 a = a_pos - 0.5;
  vec3 r = normalize(vec3(u_right.x, 0.0, u_right.z));
  v_world = i_pos.xyz + r * (a.x * s + i_fit.x) + vec3(0.0, 1.0, 0.0) * (a.y * s + i_fit.y);
  v_uv = vec3(a.x + 0.5, 0.5 - a.y, i_fit.z);
  gl_Position = u_vp * vec4(v_world - u_cam, 1.0);
}"#;

const IMPOSTOR_FS: &str = r#"#version 330 core
in vec3 v_uv; in vec3 v_world; out vec4 o;
uniform sampler2DArray u_tex; uniform vec3 u_eye, u_sun_col, u_amb; uniform float u_exposure;
//FOG
vec3 lin(vec3 c){ return pow(max(c, vec3(0.0)), vec3(2.2)); }
void main(){
  vec4 c = texture(u_tex, v_uv);
  if (c.a < 0.5) discard;
  // Lit like the foliage of the meshes it stands in for, so a forest keeps its colour with distance.
  vec3 A = lin(u_amb * 0.75);
  vec3 S = lin(u_amb * 0.75 + u_sun_col * 0.92) - A;
  vec3 lit = lin(c.rgb) * (A * 0.85 + S * 0.42);
  float dist = distance(v_world, u_eye);
  vec3 e = mix(pow(lit, vec3(1.0 / 2.2)), vec3(0.73,0.79,0.86), fogFactor(v_world, dist)) * u_exposure;
  vec3 over = max(e - vec3(0.7), vec3(0.0));
  o = vec4(min(e, vec3(0.7)) + 0.3 * (vec3(1.0) - exp(-over / 0.3)), 1.0);
}"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Shading {
    Lit,
    Satellite,
    Mask,
    Hillshade,
    Height,
    Slope,
    /// Where water runs and gathers; see `dz_core::analysis::wetness`.
    Flow,
    Density,
}
impl Shading {
    pub const ALL: [Shading; 8] = [Shading::Lit, Shading::Satellite, Shading::Mask, Shading::Hillshade, Shading::Height, Shading::Slope, Shading::Flow, Shading::Density];
    pub fn name(self) -> &'static str {
        match self {
            Shading::Lit => "Lit",
            Shading::Satellite => "Satellite",
            Shading::Mask => "Mask",
            Shading::Hillshade => "Hillshade",
            Shading::Height => "Height",
            Shading::Slope => "Slope",
            Shading::Flow => "Water flow",
            Shading::Density => "Object density",
        }
    }
}

#[derive(Clone, Copy)]
pub struct BrushView {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    pub falloff: f32,
    pub color: [f32; 3],
    pub shape: i32,
}

/// Height range and pyramid used to choose terrain patches.
pub struct TerrainLod {
    levels: Vec<Vec<[f32; 2]>>,
    dims: Vec<(usize, usize)>,
    pub cell: f32,
}

impl TerrainLod {
    pub fn build(h: &Heightmap) -> Self {
        let (w0, h0) = (h.cols.div_ceil(PATCH), h.rows.div_ceil(PATCH));
        let mut level0 = vec![[f32::MAX, f32::MIN]; w0 * h0];
        for j in 0..h.rows {
            for i in 0..h.cols {
                let v = h.at(i, j);
                let e = &mut level0[(j / PATCH) * w0 + i / PATCH];
                e[0] = e[0].min(v);
                e[1] = e[1].max(v);
            }
        }
        let mut levels = vec![level0];
        let mut dims = vec![(w0, h0)];
        while dims.last().unwrap().0 > 1 || dims.last().unwrap().1 > 1 {
            let (pw, ph) = *dims.last().unwrap();
            let (w, h2) = (pw.div_ceil(2), ph.div_ceil(2));
            let prev = levels.last().unwrap();
            let mut next = vec![[f32::MAX, f32::MIN]; w * h2];
            for j in 0..ph {
                for i in 0..pw {
                    let e = &mut next[(j / 2) * w + i / 2];
                    e[0] = e[0].min(prev[j * pw + i][0]);
                    e[1] = e[1].max(prev[j * pw + i][1]);
                }
            }
            levels.push(next);
            dims.push((w, h2));
        }
        Self { levels, dims, cell: h.cell }
    }

    /// Refreshes the pyramid over a changed rectangle.
    pub fn update(&mut self, h: &Heightmap, r: Rect) {
        let (w0, _) = self.dims[0];
        let (gx0, gy0, gx1, gy1) = (r.x0 / PATCH, r.y0 / PATCH, r.x1 / PATCH, r.y1 / PATCH);
        for gy in gy0..=gy1 {
            for gx in gx0..=gx1 {
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for j in gy * PATCH..((gy + 1) * PATCH).min(h.rows) {
                    for i in gx * PATCH..((gx + 1) * PATCH).min(h.cols) {
                        let v = h.at(i, j);
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                self.levels[0][gy * w0 + gx] = [lo, hi];
            }
        }
        let (mut ax, mut ay, mut bx, mut by) = (gx0, gy0, gx1, gy1);
        for l in 1..self.levels.len() {
            let (pw, ph) = self.dims[l - 1];
            let (w, _) = self.dims[l];
            ax /= 2;
            ay /= 2;
            bx /= 2;
            by /= 2;
            for y in ay..=by {
                for x in ax..=bx {
                    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                    for cy in y * 2..(y * 2 + 2).min(ph) {
                        for cx in x * 2..(x * 2 + 2).min(pw) {
                            let e = self.levels[l - 1][cy * pw + cx];
                            lo = lo.min(e[0]);
                            hi = hi.max(e[1]);
                        }
                    }
                    self.levels[l][y * w + x] = [lo, hi];
                }
            }
        }
    }

    pub fn ranges(&self, quality: f32) -> [f32; 20] {
        let base = PATCH as f32 * self.cell * 3.0 * quality;
        std::array::from_fn(|l| base * (1u32 << l.min(18)) as f32)
    }

    /// Patches to draw: (texel x, texel z, step, level).
    pub fn select(&self, view: &View, quality: f32) -> Vec<[f32; 4]> {
        let planes = view.planes();
        let ranges = self.ranges(quality);
        let mut out = Vec::with_capacity(1024);
        let top = self.levels.len() - 1;
        let (w, h) = self.dims[top];
        for z in 0..h {
            for x in 0..w {
                self.visit(top, x, z, view, &planes, &ranges, &mut out);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(&self, level: usize, x: usize, z: usize, view: &View, planes: &[[f32; 4]; 6], ranges: &[f32], out: &mut Vec<[f32; 4]>) {
        let (w, _) = self.dims[level];
        let e = self.levels[level][z * w + x];
        let texels = (PATCH << level) as f32;
        let size = texels * self.cell;
        let (x0, z0) = (x as f32 * size, z as f32 * size);
        let (mn, mx) = ([x0, e[0], z0], [x0 + size, e[1], z0 + size]);
        if box_outside(planes, mn, mx) {
            return;
        }
        let d = {
            let c = view.eye;
            let dx = (mn[0] - c[0]).max(0.0).max(c[0] - mx[0]);
            let dy = (mn[1] - c[1]).max(0.0).max(c[1] - mx[1]);
            let dz = (mn[2] - c[2]).max(0.0).max(c[2] - mx[2]);
            (dx * dx + dy * dy + dz * dz).sqrt()
        };
        if level == 0 || d > ranges[level - 1] {
            out.push([x as f32 * texels, z as f32 * texels, (1u32 << level) as f32, level as f32]);
            return;
        }
        let (cw, ch) = self.dims[level - 1];
        for (cx, cz) in [(x * 2, z * 2), (x * 2 + 1, z * 2), (x * 2, z * 2 + 1), (x * 2 + 1, z * 2 + 1)] {
            if cx < cw && cz < ch {
                self.visit(level - 1, cx, cz, view, planes, ranges, out);
            }
        }
    }
}

/// A model ready for upload.
pub struct MeshData {
    pub key: (u32, u8),
    /// x, y, z, nx, ny, nz, u, v
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    /// (first index, index count, colour texture, shading)
    pub batches: Vec<(u32, u32, Option<usize>, Option<usize>)>,
    /// (name, width, height, RGBA)
    pub textures: Vec<(String, u32, u32, Vec<u8>)>,
    /// The compressed mipmaps of each texture, where the file has them; taken over the RGBA.
    pub raw: Vec<Option<Arc<forest_core::paa::Raw>>>,
    /// Number of visual LODs the model has.
    pub lod_count: u8,
    pub shadings: Vec<forest_core::model3d::Shading>,
    pub impostor: Option<Vec<(usize, Vec<u8>)>>,
    /// Side length and image centre of the impostor in model metres.
    pub impostor_fit: [f32; 3],
    /// Vertices follow the terrain, as road parts do in the game.
    pub conform: bool,
    pub water: bool,
    pub water_look: dz_core::ponds::WaterLook,
    /// Lies flat on the ground (or, when it does not `conform`, on another model) and is blended over it.
    pub decal: bool,
    /// The surface of a road lying on the ground: drawn under the decals laid on it.
    pub road: bool,
}

pub const IMPOSTOR_SIZE: i32 = 192;
pub const IMPOSTOR_LAYERS: i32 = 1024;

/// A material with every slot resolved to a texture.
#[derive(Clone, Copy)]
struct MatGpu {
    /// `u_mode` of the mesh shader: 1 single layer, 2 Multi, 3 water, 4 foliage, 5 glass, 6 bark.
    mode: i32,
    maps: [glow::Texture; 15],
    xf: [f32; 60],
    xo: [f32; 45],
    reflectance: f32,
    /// Emissive, ambient, diffuse, forced diffuse, specular.
    colors: [f32; 15],
    /// Inverted channels of each slot's texture.
    inv: [f32; 60],
    power: f32,
    alpha_test: f32,
    blend: forest_core::model3d::Blend,
    top: [f32; 3],
}

/// When a batch is drawn within a frame.
const PASS_OPAQUE: u8 = 1;
const PASS_DECAL: u8 = 2;
const PASS_BLEND: u8 = 4;
const PASS_WATER: u8 = 8;

struct Model {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ebo: glow::Buffer,
    batches: Vec<(u32, u32, Option<glow::Texture>, Option<MatGpu>)>,
    /// Pass of each batch, and all of them together.
    batch_pass: Vec<u8>,
    /// Inverted channels of each batch's colour texture.
    batch_inv: Vec<[f32; 4]>,
    passes: u8,
    triangles: u32,
    conform: bool,
    decal: bool,
    road: bool,
    /// How far over the ground a decal is drawn besides its own height: more for smaller ones.
    decal_lift: f32,
    water: bool,
    water_look: dz_core::ponds::WaterLook,
    /// Names of the shared textures it holds a share of.
    textures: Vec<String>,
    /// Bytes of its vertex and index buffers.
    bytes: usize,
    /// When it was last drawn, in seconds of the renderer's clock.
    used: f32,
}

/// Draw list of one view.
#[derive(Default, Clone)]
pub struct ObjectDraw {
    /// 16 floats per instance: three matrix rows, tint.
    pub instances: Arc<Vec<f32>>,
    /// (model key, first instance, count)
    pub groups: Arc<Vec<((u32, u8), u32, u32)>>,
    /// Same layout as instances, drawn with the unit box.
    pub boxes: Arc<Vec<f32>>,
    /// 8 floats per instance: x, y, z, size, fit x, fit y, layer, unused.
    pub impostors: Arc<Vec<f32>>,
    /// Instances casting shadows, near the camera only.
    pub shadow_instances: Arc<Vec<f32>>,
    pub shadow_groups: Arc<Vec<((u32, u8), u32, u32)>>,
    /// Dynamic preview instances (e.g. Place mode ghost), kept separate so the main
    /// scene VBO cache stays valid across hover frames.
    pub preview_instances: Vec<f32>,
    pub preview_groups: Vec<((u32, u8), u32, u32)>,
    pub preview_boxes: Vec<f32>,
}

/// Lighting values the shaders use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightGpu {
    pub sun: [f32; 3],
    pub sun_color: [f32; 3],
    pub ambient: [f32; 3],
    pub fog: f32,
    pub exposure: f32,
}

/// Map config visual parameters forwarded to the GPU renderer.
#[derive(Clone, Copy, Debug)]
pub struct MapConfigGpu {
    /// Distance where surface detail starts fading (`fullDetailDist` or `surface_range * 0.21`).
    pub full_detail_dist: f32,
    /// Blend neighbouring surfaces along their relief alpha (`heightBlendingMode`).
    pub height_blending: bool,
    /// Cubic B-spline mask filtering (`bicubicMode`, or `!game_surfaces` in Editor mode).
    pub bicubic: bool,
    /// Apply `midDetailTexture` in the medium distance.
    pub use_mid_detail: bool,
    /// Apply `terrainNormalTexture` blended over `[sat_norm_start, sat_norm_end]`.
    pub use_terrain_normal: bool,
    pub sat_norm_start: f32,
    pub sat_norm_end: f32,
    pub terrain_norm_power: f32,
    /// Render `OutsideTerrain` beyond the map boundary.
    pub outside_enabled: bool,
    pub outside_synth: bool,
    /// Sea waves (`waveAmplitude`, `waveFrequency`, `waveOctaves`, `wavePersistence`).
    pub wave_amplitude: f32,
    pub wave_frequency: f32,
    pub wave_octaves: i32,
    pub wave_persistence: f32,
    /// Parsed `MatOceanOld` material parameters.
    pub ocean: dz_core::world_preview::OceanMaterial,
    /// Atmosphere & sky (`hazeDistCoef`, `hazeFogCoef`, `volFogOffset`, `starsIntensity`, textures).
    pub haze_dist_coef: f32,
    pub haze_fog_coef: f32,
    pub vol_fog_offset: f32,
    pub stars_intensity: f32,
    pub overcast: f32,
    pub use_env_texture: bool,
    pub use_atmosphere_texture: bool,
}

impl Default for MapConfigGpu {
    fn default() -> Self {
        Self {
            full_detail_dist: 40.0,
            height_blending: true,
            bicubic: false,
            use_mid_detail: false,
            use_terrain_normal: false,
            sat_norm_start: 100.0,
            sat_norm_end: 500.0,
            terrain_norm_power: 3.21,
            outside_enabled: false,
            outside_synth: true,
            wave_amplitude: 0.081,
            wave_frequency: 9.0,
            wave_octaves: 6,
            wave_persistence: 0.745,
            ocean: dz_core::world_preview::OceanMaterial::default(),
            haze_dist_coef: 0.0,
            haze_fog_coef: 1.0,
            vol_fog_offset: 0.0,
            stars_intensity: 0.0,
            overcast: 0.2,
            use_env_texture: false,
            use_atmosphere_texture: false,
        }
    }
}

#[derive(Clone)]
pub struct Frame {
    pub view: View,
    pub viewport_key: u8,
    pub patches: Arc<Vec<[f32; 4]>>,
    pub ranges: [f32; 20],
    pub shading: Shading,
    pub wireframe: bool,
    pub brush: Option<BrushView>,
    pub grid: [f32; 3],
    pub sea: f32,
    pub height_range: [f32; 2],
    pub objects: ObjectDraw,
    pub show_water: bool,
    pub surface_range: f32,
    /// Depth of the surfaces' relief in metres, for parallax; 0 is off.
    pub parallax: f32,
    /// How sharply surfaces meet along their relief, 0 to 1.
    pub blend_sharp: f32,
    /// The surfaces are drawn as the game will show them.
    pub game: bool,
    /// Each mask pixel is drawn as its own surface, without blending.
    pub pixels: bool,
    pub sea_waves: f32,
    /// How far the tide has lifted or lowered the sea, in metres.
    pub tide: f32,
    pub world: f32,
    pub tile: f32,
    pub lighting: LightGpu,
    /// Seconds, drives the water ripples.
    pub time: f32,
    /// Sun view for the shadow map.
    pub light: Option<[f32; 16]>,
    /// Depth offset against shadow acne, in shadow map depth units.
    pub shadow_bias: f32,
    /// Samples of ambient occlusion per pixel; 0 turns it off.
    pub ao: u32,
    /// Edge smoothing: 0 off, 1 FXAA, 2 with the view drawn at 1.5 times its size, 3 at twice.
    pub smoothing: u32,
    /// Map config preview overrides (detail distances, blending, waves, ocean, atmosphere, outside terrain).
    pub map_config: MapConfigGpu,
    /// Overlay the mission loot distribution heatmap over the terrain.
    pub loot_heat: bool,
}

struct MapConfigTexturesUpload {
    mid_detail: Option<(i32, i32, Vec<u8>)>,
    terrain_normal: Option<(i32, i32, Vec<u8>)>,
    env_texture: Option<(i32, i32, Vec<u8>)>,
    atmosphere_texture: Option<(i32, i32, Vec<u8>)>,
    outside_satellite: Option<(i32, i32, Vec<u8>)>,
    outside_texture: Option<(i32, i32, Vec<u8>)>,
    outside_nopx: Option<(i32, i32, Vec<u8>)>,
}

enum Upload {
    Holes { width: i32, height: i32, data: Vec<u8> },
    Reset { cols: i32, rows: i32, cell: f32, data: Vec<f32> },
    Height { x: i32, y: i32, w: i32, h: i32, data: Vec<f32> },
    Mask { width: i32, height: i32, data: Vec<u8> },
    MaskRect { x: i32, y: i32, w: i32, h: i32, data: Vec<u8> },
    Satellite { width: i32, height: i32, rgb: Vec<u8> },
    SatelliteRect { x: i32, y: i32, w: i32, h: i32, rgb: Vec<u8> },
    NoSatellite,
    Detail { width: i32, height: i32, rgb: Vec<u8>, rect: [f32; 4] },
    Palette { colors: Vec<[u8; 3]>, averages: Vec<[u8; 3]> },
    Flow { width: i32, height: i32, data: Vec<u8> },
    Density { width: i32, height: i32, data: Vec<u8> },
    LootHeat { width: i32, height: i32, data: Vec<u8> },
    Layer { index: i32, size: i32, rgba: Vec<u8>, normal: Vec<u8> },
    MapConfigTextures(Box<MapConfigTexturesUpload>),
    Mesh(Box<MeshData>),
    ClearModels,
    DropModels(Vec<(u32, u8)>),
}

/// Lightweight depth-only fragment shader for the sun shadow map (alpha-test only, no lighting/fog/SMDI).
const SHADOW_FS: &str = r#"#version 330 core
in vec2 v_uv;
in vec3 v_world;
uniform sampler2D u_tex;
uniform int u_textured;
uniform vec3 u_eye;
void main(){
  if (u_textured != 0) {
    float dist = distance(v_world, u_eye);
    float cut = mix(0.42, 0.1, clamp(dist / 350.0, 0.0, 1.0));
    if (texture(u_tex, v_uv).a < cut) discard;
  }
}
"#;

const MATERIAL_UNIFORMS: [&str; 14] = [
    "u_m1", "u_m2", "u_m3", "u_m4", "u_m5", "u_m6", "u_m7",
    "u_m8", "u_m9", "u_m10", "u_m11", "u_m12", "u_m13", "u_m14",
];

type UniformCache = Arc<HashMap<glow::Program, HashMap<String, glow::UniformLocation>>>;

unsafe fn collect_uniforms(gl: &glow::Context, progs: &[glow::Program]) -> UniformCache {
    let mut all = HashMap::with_capacity(progs.len());
    for &prog in progs {
        let count = gl.get_active_uniforms(prog);
        let mut map = HashMap::with_capacity(count as usize);
        for i in 0..count {
            if let Some(active) = gl.get_active_uniform(prog, i) {
                let base = active.name.strip_suffix("[0]").unwrap_or(&active.name);
                if let Some(loc) = gl.get_uniform_location(prog, base) {
                    map.insert(base.to_string(), loc);
                }
            }
        }
        all.insert(prog, map);
    }
    Arc::new(all)
}

struct Programs {
    terrain: glow::Program,
    outside: glow::Program,
    water: glow::Program,
    mesh: glow::Program,
    shadow: glow::Program,
    impostor: glow::Program,
    sky: glow::Program,
    post: glow::Program,
    occlusion: glow::Program,
    uniforms: UniformCache,
}

/// Off-screen image of a view, with its depth, for the passes drawn over it.
#[derive(Clone, Copy)]
struct Target {
    fbo: glow::Framebuffer,
    color: glow::Texture,
    depth: glow::Texture,
    size: [i32; 2],
}

/// Ambient occlusion of a view at the size it is shown, before it is blurred.
#[derive(Clone, Copy)]
struct OcclusionTarget {
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: [i32; 2],
}

/// Inverse of a 4 x 4 matrix, worked out in double precision.
fn invert(m: &[f64; 16]) -> Option<[f64; 16]> {
    let mut inv = [0.0f64; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    (det.abs() > 1e-300).then(|| inv.map(|v| v / det))
}

/// The view-projection matrix for positions measured from the eye, and its inverse.
fn eye_relative(vp: &[f32; 16], eye: [f32; 3]) -> Option<([f32; 16], [f32; 16])> {
    let mut m: [f64; 16] = std::array::from_fn(|i| vp[i] as f64);
    for row in 0..4 {
        m[12 + row] += m[row] * eye[0] as f64 + m[4 + row] * eye[1] as f64 + m[8 + row] * eye[2] as f64;
    }
    let inv = invert(&m)?;
    Some((m.map(|v| v as f32), inv.map(|v| v as f32)))
}

#[derive(Default)]
pub struct Renderer {
    uploads: Vec<Upload>,
    programs: Option<Programs>,
    patch_vao: Option<glow::VertexArray>,
    patch_instances: Option<glow::Buffer>,
    index_count: i32,
    quad_vao: Option<glow::VertexArray>,
    sea_vao: Option<glow::VertexArray>,
    sea_indices: i32,
    outside_vao: Option<glow::VertexArray>,
    outside_indices: i32,
    quad_vbo: Option<glow::Buffer>,
    box_vao: Option<glow::VertexArray>,
    box_vbo: Option<glow::Buffer>,
    box_ebo: Option<glow::Buffer>,
    impostor_instances: Option<glow::Buffer>,
    mesh_instances: HashMap<u8, glow::Buffer>,
    preview_instances: Option<glow::Buffer>,
    box_instances: Option<glow::Buffer>,
    height: Option<glow::Texture>,
    mask: Option<glow::Texture>,
    holes: Option<glow::Texture>,
    /// Where water gathers, for the water flow shading.
    flow: Option<glow::Texture>,
    /// Object count heatmap per 100 m cell, for the object density shading.
    density: Option<glow::Texture>,
    /// Mission loot distribution heatmap per 100 m cell, overlaid on the terrain.
    loot_heat: Option<glow::Texture>,
    sat: Option<glow::Texture>,
    sat_mips_dirty: bool,
    last_sat_mip: f32,
    detail: Option<glow::Texture>,
    detail_rect: [f32; 4],
    has_sat: bool,
    palette: Option<glow::Texture>,
    layers: Option<glow::Texture>,
    layer_normals: Option<glow::Texture>,
    mid_detail_tex: Option<glow::Texture>,
    terrain_normal_tex: Option<glow::Texture>,
    env_tex: Option<glow::Texture>,
    atmosphere_tex: Option<glow::Texture>,
    outside_sat_tex: Option<glow::Texture>,
    outside_tex: Option<glow::Texture>,
    outside_nopx_tex: Option<glow::Texture>,
    impostors: Option<glow::Texture>,
    size: [f32; 2],
    mask_size: [f32; 2],
    cell: f32,
    models: HashMap<(u32, u8), Model>,
    pub impostor_layers: HashMap<u32, i32>,
    next_impostor: i32,
    pub error: Option<String>,
    pub stats: Stats,
    /// What each view drew in its last frame, by its key: 0 the 3D view, 1 the top view,
    /// 2 the minimap. `stats` is whichever was drawn last.
    pub view_stats: [Stats; 3],
    max_tex: i32,
    max_tex_units: i32,
    instances_uploaded: HashMap<u8, *const Vec<f32>>,
    shadow_fbo: Option<glow::Framebuffer>,
    shadow_map: Option<glow::Texture>,
    shadow_buffer: Option<glow::Buffer>,
    shadow_drawn: Option<*const Vec<f32>>,
    shadow_valid: bool,
    shadow_light: Option<[f32; 16]>,
    /// GPU textures by name, shared between models, with their inverted channels.
    shared: HashMap<String, (glow::Texture, [f32; 4])>,
    /// Models holding each shared texture, its size in bytes and its largest side in pixels.
    shared_use: HashMap<String, (u32, usize, u32)>,
    /// Bytes of models and textures on the card, and how much of that is allowed before
    /// what has not been drawn for a while is let go.
    gpu_bytes: usize,
    /// What the card allows by itself, and what the settings ask for instead (0 for that).
    gpu_auto: usize,
    pub model_memory: usize,
    /// Seconds since the renderer started, and when it last looked for what to let go.
    clock: Option<std::time::Instant>,
    last_trim: f32,
    /// Models let go since the loader was last told, so it loads them again when wanted.
    pub evicted: Vec<(u32, u8)>,
    /// Visual LODs of each model, known once one of them has loaded.
    lod_counts: HashMap<u32, u8>,
    /// The opaque triangles of models that hide what is behind them, from the coarsest LOD
    /// loaded: (LOD, corners of the triangles in model space).
    occluders: HashMap<u32, (u8, Arc<Vec<[f32; 3]>>)>,
    /// Goes up whenever the terrain's heights change.
    pub height_rev: u64,
    /// Anisotropic filtering of object and surface textures; below 2 is off.
    pub anisotropy: f32,
    /// Side of the shadow map in pixels; 0 takes the default.
    pub shadow_size: i32,
    shadow_alloc: i32,
    /// Off-screen image of each view.
    targets: HashMap<u8, Target>,
    occlusion_targets: HashMap<u8, OcclusionTarget>,
    fallback: Option<[glow::Texture; 5]>,
}

// Only used on the GL thread; the pointer is an identity check and never dereferenced.
unsafe impl Send for Renderer {}

#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub triangles: u64,
    pub draw_calls: u32,
    pub patches: u32,
    pub mesh_instances: u32,
    pub impostors: u32,
    pub models: u32,
}

/// Read-only snapshot of renderer metadata taken under a brief mutex lock so CPU-side scene
/// preparation (frustum/occlusion culling, clutter generation) runs without blocking the GL thread.
pub struct RenderSnapshot {
    pub height_rev: u64,
    pub impostor_layers: HashMap<u32, i32>,
    lod_counts: HashMap<u32, u8>,
    model_tris: HashMap<(u32, u8), u32>,
    occluders: HashMap<u32, Arc<Vec<[f32; 3]>>>,
}

impl RenderSnapshot {
    pub fn lod_count(&self, model: u32) -> Option<u8> {
        self.lod_counts.get(&model).copied()
    }
    pub fn best_lod(&self, model: u32, want: u8) -> Option<(u8, u32)> {
        let last = self.lod_counts.get(&model).map_or(want, |c| c.saturating_sub(1)).max(want);
        (want..=last).chain((0..want).rev()).find_map(|l| self.model_tris.get(&(model, l)).map(|&t| (l, t)))
    }
    pub fn occluder(&self, model: u32) -> Option<&Arc<Vec<[f32; 3]>>> {
        self.occluders.get(&model)
    }
}

/// Texture unit of material slot `k` (units 0, 1 and 12 hold colour, heights and shadows).
fn material_unit(k: u32) -> u32 {
    if k <= 10 { 1 + k } else { 2 + k }
}

/// Bytes of models and textures kept on the card by default: a quarter of the card's own
/// memory where the driver tells it, from 1 to 3 GB, 1.5 GB otherwise. Drivers keep a copy
/// of much of it in the program's own memory, so more would mostly cost memory.
unsafe fn model_budget(gl: &glow::Context) -> usize {
    const GB: usize = 1 << 30;
    let ext = gl.supported_extensions();
    let kb = if ext.contains("GL_NVX_gpu_memory_info") {
        // GPU_MEMORY_INFO_DEDICATED_VIDMEM_NVX
        gl.get_parameter_i32(0x9047)
    } else if ext.contains("GL_ATI_meminfo") {
        // TEXTURE_FREE_MEMORY_ATI: free memory first, in kB.
        let mut v = [0i32; 4];
        gl.get_parameter_i32_slice(0x87FC, &mut v);
        v[0]
    } else {
        0
    };
    while gl.get_error() != glow::NO_ERROR {}
    if kb > 0 { (kb as usize * 1024 / 4).clamp(GB, 3 * GB) } else { GB * 3 / 2 }
}

unsafe fn compile(gl: &glow::Context, vs: &str, fs: &str) -> Result<glow::Program, String> {
    let program = gl.create_program()?;
    let mut shaders = Vec::new();
    for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
        let s = gl.create_shader(kind)?;
        gl.shader_source(s, &src.replace("//FOG", FOG_GLSL).replace("//WATER", WATER_GLSL).replace("//SEA", SEA_GLSL));
        gl.compile_shader(s);
        if !gl.get_shader_compile_status(s) {
            return Err(gl.get_shader_info_log(s));
        }
        gl.attach_shader(program, s);
        shaders.push(s);
    }
    gl.link_program(program);
    if !gl.get_program_link_status(program) {
        return Err(gl.get_program_info_log(program));
    }
    for s in shaders {
        gl.delete_shader(s);
    }
    Ok(program)
}

fn bytes<T>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

unsafe fn set_filter(gl: &glow::Context, target: u32, min: u32, mag: u32, wrap: u32) {
    gl.tex_parameter_i32(target, glow::TEXTURE_MIN_FILTER, min as i32);
    gl.tex_parameter_i32(target, glow::TEXTURE_MAG_FILTER, mag as i32);
    gl.tex_parameter_i32(target, glow::TEXTURE_WRAP_S, wrap as i32);
    gl.tex_parameter_i32(target, glow::TEXTURE_WRAP_T, wrap as i32);
}

unsafe fn upload_r8_linear(gl: &glow::Context, slot: &mut Option<glow::Texture>, width: i32, height: i32, data: &[u8]) -> Result<(), String> {
    if let Some(t) = slot.take() {
        gl.delete_texture(t);
    }
    if data.is_empty() || width <= 0 || height <= 0 {
        return Ok(());
    }
    let t = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(t));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8 as i32, width, height, 0, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(data)));
    set_filter(gl, glow::TEXTURE_2D, glow::LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE);
    *slot = Some(t);
    Ok(())
}

impl Renderer {
    /// Queues specific GPU models (e.g. replaced generated road pieces) to be freed on the next frame.
    pub fn drop_models(&mut self, keys: Vec<(u32, u8)>) {
        if !keys.is_empty() {
            self.uploads.push(Upload::DropModels(keys));
        }
    }

    /// The terrain of another project: nothing of the one before stays, its models neither. The
    /// model loader has to be reset along with it, or it will not load them again.
    pub fn reset_terrain(&mut self, h: &Heightmap) {
        self.uploads.retain(|u| matches!(u, Upload::Palette { .. } | Upload::Layer { .. } | Upload::MapConfigTextures(_)));
        self.uploads.push(Upload::ClearModels);
        self.replace_height(h);
    }
    /// The same terrain on another grid; the models and the rest of the map stay.
    pub fn replace_height(&mut self, h: &Heightmap) {
        self.uploads.retain(|u| !matches!(u, Upload::Reset { .. } | Upload::Height { .. } | Upload::Holes { .. }));
        self.height_rev += 1;
        self.uploads.push(Upload::Reset { cols: h.cols as i32, rows: h.rows as i32, cell: h.cell, data: h.data.clone() });
    }
    pub fn update_height(&mut self, h: &Heightmap, r: Rect) {
        self.height_rev += 1;
        let mut data = Vec::with_capacity(r.width() * r.height());
        for j in r.y0..=r.y1 {
            data.extend_from_slice(&h.data[j * h.cols + r.x0..=j * h.cols + r.x1]);
        }
        self.uploads.push(Upload::Height { x: r.x0 as i32, y: r.y0 as i32, w: r.width() as i32, h: r.height() as i32, data });
    }
    pub fn set_mask(&mut self, m: &dz_core::terrain::MaskMap) {
        // Textures above 16k would be refused by most drivers.
        let f = m.width.max(m.height).div_ceil(16384).max(1);
        let (w, h) = (m.width / f, m.height / f);
        let data = if f == 1 {
            m.data.clone()
        } else {
            let mut d = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    d.push(m.at(x * f, y * f));
                }
            }
            d
        };
        self.uploads.push(Upload::Mask { width: w as i32, height: h as i32, data });
    }
    /// Where water gathers, 0 to 255, on a grid over the whole map with row 0 on the south edge.
    pub fn set_flow(&mut self, width: usize, height: usize, data: Vec<u8>) {
        self.uploads.push(Upload::Flow { width: width as i32, height: height as i32, data });
    }
    /// Object density heatmap, 0 to 255, on a grid over the whole map with row 0 on the south edge.
    pub fn set_density(&mut self, width: usize, height: usize, data: Vec<u8>) {
        self.uploads.push(Upload::Density { width: width as i32, height: height as i32, data });
    }
    /// Loot distribution heatmap, 0 to 255, on a grid over the whole map with row 0 on the south edge.
    /// An empty buffer clears the texture.
    pub fn set_loot_heat(&mut self, width: usize, height: usize, data: Vec<u8>) {
        self.uploads.push(Upload::LootHeat { width: width as i32, height: height as i32, data });
    }
    pub fn set_holes(&mut self, w: &dz_core::world::World) {
        let (cols, rows) = (w.height.cols, w.height.rows);
        let mut data = Vec::new();
        if !w.holes.is_empty() || !w.tunnel_holes.is_empty() {
            data = vec![0u8; cols * rows];
            for [x, y] in w.holes.iter().chain(&w.tunnel_holes) {
                if let Some(cell) = data.get_mut(*y as usize * cols + *x as usize) { *cell = 1; }
            }
        }
        self.uploads.push(Upload::Holes { width: cols as i32, height: rows as i32, data });
    }
    /// A rectangle of mask values from elsewhere than the map (the surfaces as the game shows
    /// them); only for masks the texture holds whole.
    pub fn update_mask_data(&mut self, m: &dz_core::terrain::MaskMap, r: Rect, data: Vec<u8>) -> bool {
        if m.width.max(m.height) > 16384 {
            return false;
        }
        self.uploads.push(Upload::MaskRect { x: r.x0 as i32, y: r.y0 as i32, w: r.width() as i32, h: r.height() as i32, data });
        true
    }
    pub fn update_mask(&mut self, m: &dz_core::terrain::MaskMap, r: Rect) {
        // A mask over 16k is shown at a fraction of its size: only the changed part of that is sent.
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
            self.uploads.push(Upload::MaskRect { x: x0 as i32, y: y0 as i32, w: (x1 - x0 + 1) as i32, h: (y1 - y0 + 1) as i32, data });
            return;
        }
        let mut data = Vec::with_capacity(r.width() * r.height());
        for y in r.y0..=r.y1 {
            data.extend_from_slice(&m.data[y * m.width + r.x0..=y * m.width + r.x1]);
        }
        self.uploads.push(Upload::MaskRect { x: r.x0 as i32, y: r.y0 as i32, w: r.width() as i32, h: r.height() as i32, data });
    }
    pub fn set_satellite(&mut self, s: Option<&dz_core::terrain::RgbImage>) {
        match s {
            Some(s) => {
                let img = if s.width.max(s.height) > 4096 { s.resized(4096, 4096) } else { s.clone() };
                self.uploads.push(Upload::Satellite { width: img.width as i32, height: img.height as i32, rgb: img.data });
            }
            None => self.uploads.push(Upload::NoSatellite),
        }
    }
    /// Shows a changed part of the satellite image without sending all of it again.
    pub fn update_satellite(&mut self, s: &dz_core::terrain::RgbImage, r: dz_core::satmod::PixelRect) {
        // The texture is the image itself, or the image scaled to 4096 pixels a side.
        let (tw, th) = if s.width.max(s.height) > 4096 { (4096usize, 4096usize) } else { (s.width, s.height) };
        if s.width == 0 || s.height == 0 {
            return;
        }
        let (x0, y0) = (r.x0 * tw / s.width, r.y0 * th / s.height);
        let (x1, y1) = (((r.x1 + 1) * tw).div_ceil(s.width).min(tw).max(x0 + 1) - 1, ((r.y1 + 1) * th).div_ceil(s.height).min(th).max(y0 + 1) - 1);
        let mut rgb = Vec::with_capacity((x1 - x0 + 1) * (y1 - y0 + 1) * 3);
        for y in y0..=y1 {
            let sy = ((y * 2 + 1) * s.height / (th * 2)).min(s.height - 1);
            for x in x0..=x1 {
                let sx = ((x * 2 + 1) * s.width / (tw * 2)).min(s.width - 1);
                let o = (sy * s.width + sx) * 3;
                rgb.extend_from_slice(&s.data[o..o + 3]);
            }
        }
        self.uploads.push(Upload::SatelliteRect { x: x0 as i32, y: y0 as i32, w: (x1 - x0 + 1) as i32, h: (y1 - y0 + 1) as i32, rgb });
    }
    /// Sets the high resolution satellite window around a map position.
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
        let rect = [x0 as f32 / s.width as f32, y0 as f32 / s.height as f32, side as f32 / s.width as f32, side as f32 / s.height as f32];
        self.uploads.push(Upload::Detail { width: side as i32, height: side as i32, rgb, rect });
        rect
    }
    pub fn set_palette(&mut self, colors: Vec<[u8; 3]>, averages: Vec<[u8; 3]>) {
        self.uploads.push(Upload::Palette { colors, averages });
    }
    pub fn set_layer(&mut self, index: usize, size: usize, rgba: Vec<u8>, normal: Vec<u8>) {
        self.uploads.push(Upload::Layer { index: index as i32, size: size as i32, rgba, normal });
    }
    pub fn set_map_config_textures(&mut self, a: &crate::models::MapConfigAssets) {
        let pack = |t: &Option<crate::models::DecodedTexture>| t.as_ref().map(|d| (d.width as i32, d.height as i32, d.rgba.clone()));
        self.uploads.push(Upload::MapConfigTextures(Box::new(MapConfigTexturesUpload {
            mid_detail: pack(&a.mid_detail),
            terrain_normal: pack(&a.terrain_normal),
            env_texture: pack(&a.env_texture),
            atmosphere_texture: pack(&a.atmosphere_texture),
            outside_satellite: pack(&a.outside_satellite),
            outside_texture: pack(&a.outside_texture),
            outside_nopx: pack(&a.outside_nopx),
        })));
    }
    pub fn add_mesh(&mut self, m: MeshData) {
        self.uploads.push(Upload::Mesh(Box::new(m)));
    }
    /// Number of visual LODs of a model, once any of them has loaded.
    /// The triangles of `model` that hide what is behind them, when it has any loaded.
    /// Keeps the opaque triangles of a model as it is loaded, from its coarsest LOD loaded
    /// so far: only surfaces drawn solid hide anything; glass, alpha-tested and blended ones,
    /// leaves and water never do.
    fn keep_occluder(&mut self, m: &MeshData) {
        /// More than this is not worth drawing on the CPU every time the view changes.
        const MAX_TRIANGLES: usize = 40_000;
        if m.water || m.decal || m.conform || m.key.0 >= crate::viewport::MISSION_BASE {
            return;
        }
        if self.occluders.get(&m.key.0).is_some_and(|o| o.0 >= m.key.1) {
            return;
        }
        // Walls are drawn by the plain and the multi-layer shaders. A colour texture with alpha
        // (`_ca`), a window or glass may let the view through even when drawn opaque.
        let solid = |shading: Option<usize>, texture: Option<usize>| {
            let name = texture.and_then(|t| m.textures.get(t)).map(|t| t.0.to_ascii_lowercase()).unwrap_or_default();
            let see_through = name.contains("_ca.") || name.ends_with(",ca)") || name.contains("window") || name.contains("glass");
            !see_through && shading.and_then(|s| m.shadings.get(s)).is_some_and(|s| {
                matches!(s.kind, forest_core::model3d::ShadingKind::Super | forest_core::model3d::ShadingKind::Multi) && s.alpha_test == 0.0 && s.blend == forest_core::model3d::Blend::Opaque && !s.hidden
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

    /// The loaded LOD nearest to the wanted one, coarser ones first, with its triangles.
    pub fn best_lod(&self, model: u32, want: u8) -> Option<(u8, u32)> {
        let last = self.lod_counts.get(&model).map_or(want, |c| c.saturating_sub(1)).max(want);
        (want..=last).chain((0..want).rev()).find_map(|l| self.models.get(&(model, l)).map(|m| (l, m.triangles)))
    }
    pub fn has_model(&self, key: (u32, u8)) -> bool {
        self.models.contains_key(&key)
    }
    /// Number of loaded model LODs plus impostor layers, for quick cache-freshness checks.
    pub fn loaded_count(&self) -> usize {
        self.stats.models as usize + self.impostor_layers.len()
    }
    /// Lightweight read-only snapshot of loaded models, LODs, impostors, and occluders so the
    /// viewport can release the renderer mutex before running CPU occlusion and clutter placement.
    pub fn snapshot(&self) -> RenderSnapshot {
        RenderSnapshot {
            height_rev: self.height_rev,
            impostor_layers: self.impostor_layers.clone(),
            lod_counts: self.lod_counts.clone(),
            model_tris: self.models.iter().map(|(&k, m)| (k, m.triangles)).collect(),
            occluders: self.occluders.iter().map(|(&k, (_, tris))| (k, Arc::clone(tris))).collect(),
        }
    }
    /// Drops every model and texture, so they load again with the current settings.
    pub fn clear_models(&mut self) {
        self.uploads.retain(|u| !matches!(u, Upload::Mesh(_)));
        self.uploads.push(Upload::ClearModels);
    }

    unsafe fn init(&mut self, gl: &glow::Context) -> Result<(), String> {
        if self.programs.is_some() {
            return Ok(());
        }
        self.max_tex = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE);
        self.max_tex_units = gl.get_parameter_i32(glow::MAX_TEXTURE_IMAGE_UNITS);
        if self.gpu_auto == 0 {
            self.gpu_auto = model_budget(gl);
        }
        let terrain = compile(gl, TERRAIN_VS, TERRAIN_FS)?;
        let outside = compile(gl, OUTSIDE_VS, OUTSIDE_FS)?;
        let water = compile(gl, WATER_VS, WATER_FS)?;
        let mesh = compile(gl, MESH_VS, MESH_FS)?;
        let shadow = compile(gl, MESH_VS, SHADOW_FS)?;
        let impostor = compile(gl, IMPOSTOR_VS, IMPOSTOR_FS)?;
        let sky = compile(gl, SKY_VS, SKY_FS)?;
        let post = compile(gl, SKY_VS, POST_FS)?;
        let occlusion = compile(gl, SKY_VS, AO_FS)?;
        let uniforms = collect_uniforms(gl, &[terrain, outside, water, mesh, shadow, impostor, sky, post, occlusion]);
        self.programs = Some(Programs { terrain, outside, water, mesh, shadow, impostor, sky, post, occlusion, uniforms });
        // Patch grid.
        let n = PATCH as u32;
        let mut verts = Vec::with_capacity(((n + 1) * (n + 1) * 2) as usize);
        for z in 0..=n {
            for x in 0..=n {
                verts.push(x as f32);
                verts.push(z as f32);
            }
        }
        let mut idx: Vec<u32> = Vec::with_capacity((n * n * 6) as usize);
        for z in 0..n {
            for x in 0..n {
                let a = z * (n + 1) + x;
                let (b, c, d) = (a + 1, a + n + 1, a + n + 2);
                idx.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        self.index_count = idx.len() as i32;
        let vao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(vao));
        let vbo = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&verts), glow::STATIC_DRAW);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
        let ebo = gl.create_buffer()?;
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&idx), glow::STATIC_DRAW);
        let inst = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(inst));
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, 16, 0);
        gl.vertex_attrib_divisor(1, 1);
        self.patch_vao = Some(vao);
        self.patch_instances = Some(inst);

        // Quad for water and impostors.
        let quad: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let qvao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(qvao));
        let qvbo = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(qvbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&quad), glow::STATIC_DRAW);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
        self.quad_vao = Some(qvao);

        // Grid for the sea surface.
        const SEA: u32 = 360;
        let mut sea: Vec<f32> = Vec::with_capacity(((SEA + 1) * (SEA + 1) * 2) as usize);
        let mut sea_i: Vec<u32> = Vec::with_capacity((SEA * SEA * 6) as usize);
        for y in 0..=SEA {
            for x in 0..=SEA {
                sea.extend_from_slice(&[x as f32 / SEA as f32, y as f32 / SEA as f32]);
                if x < SEA && y < SEA {
                    let at = y * (SEA + 1) + x;
                    sea_i.extend_from_slice(&[at, at + 1, at + SEA + 1, at + 1, at + SEA + 2, at + SEA + 1]);
                }
            }
        }
        let svao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(svao));
        let svbo = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(svbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&sea), glow::STATIC_DRAW);
        let sebo = gl.create_buffer()?;
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(sebo));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&sea_i), glow::STATIC_DRAW);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
        self.sea_vao = Some(svao);
        self.sea_indices = sea_i.len() as i32;
        self.quad_vbo = Some(qvbo);

        // Concentric square skirt mesh around [0, 1] x [0, 1] for OutsideTerrain (seamless at map edge).
        const RINGS: u32 = 48;
        const SIDE_SEGS: u32 = 64;
        const PERIM: u32 = SIDE_SEGS * 4;
        let mut out_v: Vec<f32> = Vec::with_capacity(((RINGS + 1) * PERIM * 2) as usize);
        let mut out_i: Vec<u32> = Vec::with_capacity((RINGS * PERIM * 6) as usize);
        for r in 0..=RINGS {
            let t = r as f32 / RINGS as f32;
            // Quadratic radial spacing: crisp near the map border, wide toward the horizon (up to 2.5x world out).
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
        let ovao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(ovao));
        let ovbo = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(ovbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&out_v), glow::STATIC_DRAW);
        let oebo = gl.create_buffer()?;
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(oebo));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&out_i), glow::STATIC_DRAW);
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
        self.outside_vao = Some(ovao);
        self.outside_indices = out_i.len() as i32;

        // Unit box, y from 0 to 1: position, normal, uv.
        let mut b: Vec<f32> = Vec::new();
        let mut bi: Vec<u32> = Vec::new();
        let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
            ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ];
        for (n, u, v) in faces {
            let base = (b.len() / 10) as u32;
            for (s, t) in [(-0.5f32, -0.5f32), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                let p = [n[0] * 0.5 + u[0] * s + v[0] * t, n[1] * 0.5 + u[1] * s + v[1] * t + 0.5, n[2] * 0.5 + u[2] * s + v[2] * t];
                b.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2], 0.0, 0.0, 0.0, 0.0]);
            }
            bi.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
        }
        let bvao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(bvao));
        let bvbo = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(bvbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&b), glow::STATIC_DRAW);
        Self::mesh_attributes(gl);
        let bebo = gl.create_buffer()?;
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(bebo));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&bi), glow::STATIC_DRAW);
        self.box_vao = Some(bvao);
        self.box_vbo = Some(bvbo);
        self.box_ebo = Some(bebo);
        self.box_instances = Some(gl.create_buffer()?);
        self.preview_instances = Some(gl.create_buffer()?);
        self.impostor_instances = Some(gl.create_buffer()?);

        // Fallbacks so shaders always have valid inputs.
        let pal = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(pal));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB8 as i32, 256, 2, 0, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&vec![128u8; 256 * 2 * 3])));
        set_filter(gl, glow::TEXTURE_2D, glow::NEAREST, glow::NEAREST, glow::CLAMP_TO_EDGE);
        self.palette = Some(pal);
        let layers = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(layers));
        gl.tex_image_3d(glow::TEXTURE_2D_ARRAY, 0, glow::RGBA8 as i32, 512, 512, 64, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        set_filter(gl, glow::TEXTURE_2D_ARRAY, glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR, glow::REPEAT);
        self.layers = Some(layers);
        let normals = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(normals));
        gl.tex_image_3d(glow::TEXTURE_2D_ARRAY, 0, glow::RGBA8 as i32, 512, 512, 64, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        set_filter(gl, glow::TEXTURE_2D_ARRAY, glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR, glow::REPEAT);
        self.layer_normals = Some(normals);
        let imp = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, Some(imp));
        gl.tex_image_3d(glow::TEXTURE_2D_ARRAY, 0, glow::RGBA8 as i32, IMPOSTOR_SIZE, IMPOSTOR_SIZE, IMPOSTOR_LAYERS, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        set_filter(gl, glow::TEXTURE_2D_ARRAY, glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE);
        self.impostors = Some(imp);
        Ok(())
    }

    unsafe fn mesh_attributes(gl: &glow::Context) {
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 40, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, 40, 12);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_f32(2, 2, glow::FLOAT, false, 40, 24);
        gl.enable_vertex_attrib_array(7);
        gl.vertex_attrib_pointer_f32(7, 2, glow::FLOAT, false, 40, 32);
    }

    unsafe fn bind_mesh_instances(gl: &glow::Context, buffer: glow::Buffer, first: u32) {
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
        for k in 0..4u32 {
            gl.enable_vertex_attrib_array(3 + k);
            gl.vertex_attrib_pointer_f32(3 + k, 4, glow::FLOAT, false, 64, (first * 64 + k * 16) as i32);
            gl.vertex_attrib_divisor(3 + k, 1);
        }
    }

    unsafe fn process_uploads(&mut self, gl: &glow::Context) -> Result<(), String> {
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        // Models stream in for a few milliseconds a frame, so the interface stays smooth and
        // what the workers have loaded does not wait long in memory.
        let started = std::time::Instant::now();
        let mut meshes_this_frame = 0;
        let mut layers_dirty = false;
        let mut layer_normals_dirty = false;
        let mut sat_rect_this_frame = false;
        let mut rest = Vec::new();
        for u in std::mem::take(&mut self.uploads) {
            match u {
                Upload::Reset { cols, rows, cell, data } => {
                    if let Some(t) = self.height.take() {
                        gl.delete_texture(t);
                    }
                    let t = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R32F as i32, cols, rows, 0, glow::RED, glow::FLOAT, glow::PixelUnpackData::Slice(Some(bytes(&data))));
                    set_filter(gl, glow::TEXTURE_2D, glow::LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE);
                    self.height = Some(t);
                    self.size = [cols as f32, rows as f32];
                    self.cell = cell;
                }
                Upload::Height { x, y, w, h, data } => {
                    if let Some(t) = self.height {
                        gl.bind_texture(glow::TEXTURE_2D, Some(t));
                        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, x, y, w, h, glow::RED, glow::FLOAT, glow::PixelUnpackData::Slice(Some(bytes(&data))));
                    }
                }
                Upload::Flow { width, height, data } => {
                    upload_r8_linear(gl, &mut self.flow, width, height, &data)?;
                }
                Upload::Density { width, height, data } => {
                    upload_r8_linear(gl, &mut self.density, width, height, &data)?;
                }
                Upload::LootHeat { width, height, data } => {
                    upload_r8_linear(gl, &mut self.loot_heat, width, height, &data)?;
                }
                Upload::Holes { width, height, data } => {
                    if let Some(t) = self.holes.take() {
                        gl.delete_texture(t);
                    }
                    if !data.is_empty() {
                        let t = gl.create_texture()?;
                        gl.bind_texture(glow::TEXTURE_2D, Some(t));
                        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8UI as i32, width, height, 0, glow::RED_INTEGER, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&data)));
                        set_filter(gl, glow::TEXTURE_2D, glow::NEAREST, glow::NEAREST, glow::CLAMP_TO_EDGE);
                        self.holes = Some(t);
                    }
                }
                Upload::Mask { width, height, data } => {
                    if let Some(t) = self.mask.take() {
                        gl.delete_texture(t);
                    }
                    let t = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8UI as i32, width, height, 0, glow::RED_INTEGER, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&data)));
                    set_filter(gl, glow::TEXTURE_2D, glow::NEAREST, glow::NEAREST, glow::CLAMP_TO_EDGE);
                    self.mask = Some(t);
                    self.mask_size = [width as f32, height as f32];
                }
                Upload::MaskRect { x, y, w, h, data } => {
                    if let Some(t) = self.mask {
                        gl.bind_texture(glow::TEXTURE_2D, Some(t));
                        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, x, y, w, h, glow::RED_INTEGER, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&data)));
                    }
                }
                Upload::Satellite { width, height, rgb } => {
                    if let Some(t) = self.sat.take() {
                        gl.delete_texture(t);
                    }
                    let t = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB8 as i32, width, height, 0, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&rgb)));
                    gl.generate_mipmap(glow::TEXTURE_2D);
                    set_filter(gl, glow::TEXTURE_2D, glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE);
                    self.sat = Some(t);
                    self.has_sat = true;
                    self.sat_mips_dirty = false;
                }
                Upload::SatelliteRect { x, y, w, h, rgb } => {
                    if let Some(t) = self.sat {
                        gl.bind_texture(glow::TEXTURE_2D, Some(t));
                        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, x, y, w, h, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&rgb)));
                        sat_rect_this_frame = true;
                        self.sat_mips_dirty = true;
                    }
                }
                Upload::NoSatellite => {
                    self.has_sat = false;
                    self.sat_mips_dirty = false;
                }
                Upload::Detail { width, height, rgb, rect } => {
                    let t = match self.detail {
                        Some(t) => t,
                        None => {
                            let t = gl.create_texture()?;
                            self.detail = Some(t);
                            t
                        }
                    };
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB8 as i32, width, height, 0, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&rgb)));
                    gl.generate_mipmap(glow::TEXTURE_2D);
                    set_filter(gl, glow::TEXTURE_2D, glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE);
                    self.detail_rect = rect;
                }
                Upload::Palette { colors, averages } => {
                    let mut d = vec![128u8; 256 * 2 * 3];
                    for (i, c) in colors.iter().take(256).enumerate() {
                        d[i * 3..i * 3 + 3].copy_from_slice(c);
                    }
                    for (i, c) in averages.iter().take(256).enumerate() {
                        d[(256 + i) * 3..(256 + i) * 3 + 3].copy_from_slice(c);
                    }
                    gl.bind_texture(glow::TEXTURE_2D, self.palette);
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, 256, 2, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&d)));
                }
                Upload::Layer { index, size, rgba, normal } => {
                    if index < 64 && size == 512 {
                        gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.layers);
                        gl.tex_sub_image_3d(glow::TEXTURE_2D_ARRAY, 0, 0, 0, index, 512, 512, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&rgba)));
                        layers_dirty = true;
                        if normal.len() == rgba.len() {
                            gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.layer_normals);
                            gl.tex_sub_image_3d(glow::TEXTURE_2D_ARRAY, 0, 0, 0, index, 512, 512, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&normal)));
                            layer_normals_dirty = true;
                        }
                    }
                }
                Upload::MapConfigTextures(pack) => {
                    let aniso = self.anisotropy;
                    let put = |slot: &mut Option<glow::Texture>, img: Option<(i32, i32, Vec<u8>)>, wrap: u32| -> Result<(), String> {
                        if let Some(old) = slot.take() {
                            gl.delete_texture(old);
                        }
                        if let Some((w, h, rgba)) = img {
                            let t = gl.create_texture()?;
                            gl.bind_texture(glow::TEXTURE_2D, Some(t));
                            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&rgba)));
                            gl.generate_mipmap(glow::TEXTURE_2D);
                            set_filter(gl, glow::TEXTURE_2D, glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR, wrap);
                            if aniso >= 2.0 {
                                gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY, aniso.min(16.0));
                            }
                            *slot = Some(t);
                        }
                        Ok(())
                    };
                    put(&mut self.mid_detail_tex, pack.mid_detail, glow::REPEAT)?;
                    put(&mut self.terrain_normal_tex, pack.terrain_normal, glow::CLAMP_TO_EDGE)?;
                    put(&mut self.env_tex, pack.env_texture, glow::REPEAT)?;
                    put(&mut self.atmosphere_tex, pack.atmosphere_texture, glow::CLAMP_TO_EDGE)?;
                    put(&mut self.outside_sat_tex, pack.outside_satellite, glow::MIRRORED_REPEAT)?;
                    put(&mut self.outside_tex, pack.outside_texture, glow::REPEAT)?;
                    put(&mut self.outside_nopx_tex, pack.outside_nopx, glow::REPEAT)?;
                }
                Upload::ClearModels => {
                    for (_, m) in self.models.drain() {
                        gl.delete_vertex_array(m.vao);
                        gl.delete_buffer(m.vbo);
                        gl.delete_buffer(m.ebo);
                    }
                    for (_, (t, _)) in self.shared.drain() {
                        gl.delete_texture(t);
                    }
                    self.shared_use.clear();
                    self.gpu_bytes = 0;
                    self.evicted.clear();
                    self.lod_counts.clear();
                    self.occluders.clear();
                    self.impostor_layers.clear();
                    self.next_impostor = 0;
                }
                Upload::DropModels(keys) => {
                    for key in keys {
                        let Some(m) = self.models.remove(&key) else { continue };
                        gl.delete_vertex_array(m.vao);
                        gl.delete_buffer(m.vbo);
                        gl.delete_buffer(m.ebo);
                        self.gpu_bytes = self.gpu_bytes.saturating_sub(m.bytes);
                        for name in &m.textures {
                            let Some(u) = self.shared_use.get_mut(name) else { continue };
                            u.0 = u.0.saturating_sub(1);
                            if u.0 == 0 {
                                let size = u.1;
                                self.shared_use.remove(name);
                                if let Some((t, _)) = self.shared.remove(name) {
                                    gl.delete_texture(t);
                                }
                                self.gpu_bytes = self.gpu_bytes.saturating_sub(size);
                            }
                        }
                    }
                }
                Upload::Mesh(m) => {
                    // A few per frame keep the interface smooth while models stream in.
                    if meshes_this_frame >= 2 && started.elapsed().as_secs_f32() > 0.006 {
                        rest.push(Upload::Mesh(m));
                        continue;
                    }
                    meshes_this_frame += 1;
                    self.upload_mesh(gl, *m)?;
                }
            }
        }
        if layers_dirty {
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.layers);
            gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        }
        if layer_normals_dirty {
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.layer_normals);
            gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
        }
        // Throttle full mipmap regeneration while painting satellite strokes, then flush when idle.
        if self.sat_mips_dirty {
            let now = self.now();
            if !sat_rect_this_frame || now - self.last_sat_mip >= 0.2 {
                if let Some(t) = self.sat {
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.generate_mipmap(glow::TEXTURE_2D);
                }
                self.sat_mips_dirty = false;
                self.last_sat_mip = now;
            }
        }
        self.uploads.extend(rest);
        Ok(())
    }

    unsafe fn upload_mesh(&mut self, gl: &glow::Context, m: MeshData) -> Result<(), String> {
        if let Some(levels) = &m.impostor {
            if self.next_impostor < IMPOSTOR_LAYERS && !self.impostor_layers.contains_key(&m.key.0) {
                let layer = self.next_impostor;
                self.next_impostor += 1;
                gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.impostors);
                for (level, (side, rgba)) in levels.iter().enumerate() {
                    gl.tex_sub_image_3d(glow::TEXTURE_2D_ARRAY, level as i32, 0, 0, layer, *side as i32, *side as i32, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(rgba)));
                }
                self.impostor_layers.insert(m.key.0, layer);
            }
        }
        self.lod_counts.insert(m.key.0, m.lod_count.max(1));
        self.keep_occluder(&m);
        // Two requests can end at the same LOD of a model with few of them.
        if m.indices.is_empty() || self.models.contains_key(&m.key) {
            return Ok(());
        }
        let vao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(vao));
        let vbo = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&m.vertices), glow::STATIC_DRAW);
        Self::mesh_attributes(gl);
        let ebo = gl.create_buffer()?;
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
        gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, bytes(&m.indices), glow::STATIC_DRAW);
        let mut textures: Vec<(glow::Texture, [f32; 4])> = Vec::with_capacity(m.textures.len());
        let mut held: Vec<String> = Vec::with_capacity(m.textures.len());
        for (i, (name, w, h, rgba)) in m.textures.iter().enumerate() {
            if !held.contains(name) {
                held.push(name.clone());
            }
            let raw = m.raw.get(i).and_then(|r| r.as_ref());
            // Far LODs bring their textures smaller; a nearer one brings them larger, and the
            // texture every model of that name shares is filled again at the larger size.
            let side = raw.and_then(|r| r.mips.first()).map_or((*w).max(*h), |m| m.0.max(m.1));
            let have = self.shared.get(name).copied();
            let had = self.shared_use.get(name).map(|u| (u.1, u.2));
            if let (Some(t), Some((_, had_side))) = (have, had) {
                if had_side >= side {
                    textures.push(t);
                    continue;
                }
            }
            let t = match have {
                Some(t) => t.0,
                None => gl.create_texture()?,
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            let mut inv = [0.0f32; 4];
            match raw {
                Some(raw) => {
                    // The file's own DXT mipmaps go to the card as they are.
                    let format = if raw.dxt5 { glow::COMPRESSED_RGBA_S3TC_DXT5_EXT } else { glow::COMPRESSED_RGBA_S3TC_DXT1_EXT };
                    for (level, (w, h, data)) in raw.mips.iter().enumerate() {
                        gl.compressed_tex_image_2d(glow::TEXTURE_2D, level as i32, format as i32, *w as i32, *h as i32, 0, data.len() as i32, data);
                    }
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, raw.mips.len() as i32 - 1);
                    // Channels are rearranged when sampled; an inverted one is left to the shader.
                    for (target, param, channel) in [(1, glow::TEXTURE_SWIZZLE_R, 0), (2, glow::TEXTURE_SWIZZLE_G, 1), (3, glow::TEXTURE_SWIZZLE_B, 2), (0, glow::TEXTURE_SWIZZLE_A, 3)] {
                        let source = raw.swizzle[target];
                        let from = match source {
                            0 | 4 => glow::ALPHA,
                            1 | 5 => glow::RED,
                            2 | 6 => glow::GREEN,
                            3 | 7 => glow::BLUE,
                            _ => glow::ONE,
                        };
                        gl.tex_parameter_i32(glow::TEXTURE_2D, param, from as i32);
                        if (4..8).contains(&source) {
                            inv[channel] = 1.0;
                        }
                    }
                    set_filter(gl, glow::TEXTURE_2D, if raw.mips.len() > 1 { glow::LINEAR_MIPMAP_LINEAR } else { glow::LINEAR }, glow::LINEAR, glow::REPEAT);
                }
                None => {
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, *w as i32, *h as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(rgba)));
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, 1000);
                    gl.generate_mipmap(glow::TEXTURE_2D);
                    set_filter(gl, glow::TEXTURE_2D, glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR, glow::REPEAT);
                }
            }
            if self.anisotropy >= 2.0 {
                gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY, self.anisotropy.min(16.0));
            }
            let size = match raw {
                Some(raw) => raw.mips.iter().map(|(_, _, d)| d.len()).sum(),
                None => *w as usize * *h as usize * 16 / 3,
            };
            let refs = match self.shared_use.get(name) {
                Some(u) => {
                    self.gpu_bytes = self.gpu_bytes.saturating_sub(u.1);
                    u.0
                }
                None => 0,
            };
            self.shared_use.insert(name.clone(), (refs, size, side));
            self.gpu_bytes += size;
            // Models holding the texture keep its inverted channels; they are the same file's.
            let inv = have.map_or(inv, |h| h.1);
            self.shared.insert(name.clone(), (t, inv));
            textures.push((t, inv));
        }
        let fallback = match self.fallback {
            Some(f) => f,
            None => {
                let mut list = Vec::new();
                for rgba in [[255u8, 255, 255, 255], [128, 128, 128, 255], [128, 128, 255, 255], [0, 0, 0, 0], [128, 0, 255, 255]] {
                    let t = gl.create_texture()?;
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&rgba)));
                    set_filter(gl, glow::TEXTURE_2D, glow::NEAREST, glow::NEAREST, glow::REPEAT);
                    list.push(t);
                }
                let f = [list[0], list[1], list[2], list[3], list[4]];
                self.fallback = Some(f);
                f
            }
        };
        let [white, gray, flat, clear, dtsmdi] = fallback;
        use forest_core::model3d::{Blend, ShadingKind};
        let mut batches = Vec::with_capacity(m.batches.len());
        let mut batch_pass = Vec::with_capacity(m.batches.len());
        let mut batch_inv = Vec::with_capacity(m.batches.len());
        for (f, c, t, sh) in &m.batches {
            let base_slot = t.and_then(|i| textures.get(i).copied());
            let base = base_slot.map(|b| b.0);
            let shading = sh.and_then(|i| m.shadings.get(i));
            // Passes that only feed the game's depth or shadow buffers have nothing to show.
            if shading.is_some_and(|s| s.hidden) {
                continue;
            }
            let mat = shading.map(|s| {
                let defaults = match s.kind {
                    ShadingKind::Multi => [gray, gray, gray, gray, clear, clear, white, flat, flat, flat, flat, dtsmdi, dtsmdi, dtsmdi, dtsmdi],
                    _ => [gray, flat, gray, clear, white, white, gray, gray, gray, gray, gray, gray, gray, gray, gray],
                };
                let mut maps = defaults;
                if s.kind == ShadingKind::Tree {
                    maps[3] = gray;
                }
                let mut inv = [0.0f32; 60];
                for k in 0..15 {
                    if let Some((tex, flip)) = s.maps[k].and_then(|i| textures.get(i).copied()) {
                        maps[k] = tex;
                        inv[k * 4..k * 4 + 4].copy_from_slice(&flip);
                    }
                }
                if !s.multi() {
                    maps[0] = base.unwrap_or(gray);
                    inv[..4].copy_from_slice(&base_slot.map_or([0.0; 4], |b| b.1));
                }
                let (mut xf, mut xo) = ([0.0f32; 60], [0.0f32; 45]);
                for k in 0..15 {
                    xf[k * 4..k * 4 + 4].copy_from_slice(&s.xf[k]);
                    xo[k * 3..k * 3 + 3].copy_from_slice(&s.xo[k]);
                }
                let mut colors = [0.0f32; 15];
                for (k, v) in [s.emissive, s.ambient, s.diffuse, s.forced_diffuse, s.specular].iter().enumerate() {
                    colors[k * 3..k * 3 + 3].copy_from_slice(v);
                }
                let mode = match s.kind {
                    ShadingKind::Super => 1,
                    ShadingKind::Multi => 2,
                    ShadingKind::Water => 3,
                    ShadingKind::Tree if s.trunk => 6,
                    ShadingKind::Tree => 4,
                    ShadingKind::Glass => 5,
                };
                MatGpu { mode, maps, xf, xo, reflectance: s.reflectance, colors, inv, power: s.specular_power, alpha_test: s.alpha_test, blend: s.blend, top: s.top.unwrap_or([-1.0, 0.0, 0.0]) }
            });
            batch_pass.push(if m.water || mat.as_ref().is_some_and(|x| x.mode == 3) {
                PASS_WATER
            } else if m.decal {
                PASS_DECAL
            } else if mat.as_ref().is_some_and(|x| x.blend != Blend::Opaque) {
                PASS_BLEND
            } else {
                PASS_OPAQUE
            });
            batch_inv.push(base_slot.map_or([0.0; 4], |b| b.1));
            batches.push((*f, *c, base, mat));
        }
        let passes = batch_pass.iter().fold(0, |a, b| a | b);
        let triangles = m.indices.len() as u32 / 3;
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
        for name in &held {
            if let Some(u) = self.shared_use.get_mut(name) {
                u.0 += 1;
            }
        }
        let size = m.vertices.len() * 4 + m.indices.len() * 4;
        self.gpu_bytes += size;
        let used = self.now();
        self.models.insert(m.key, Model { vao, vbo, ebo, batches, batch_pass, batch_inv, passes, triangles, conform: m.conform, decal: m.decal, road: m.road, decal_lift, water: m.water, water_look: m.water_look, textures: held, bytes: size, used });
        Ok(())
    }

    fn now(&mut self) -> f32 {
        self.clock.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f32()
    }

    /// Marks the models of a draw list as just drawn.
    fn touch(&mut self, groups: &[((u32, u8), u32, u32)]) {
        let now = self.now();
        for (key, _, _) in groups {
            if let Some(m) = self.models.get_mut(key) {
                m.used = now;
            }
        }
    }

    /// Bytes of models and textures on the card.
    pub fn gpu_bytes(&self) -> usize {
        self.gpu_bytes
    }
    /// What the card holds, for the test scripts.
    pub fn memory_report(&self) -> String {
        let tex: usize = self.shared_use.values().map(|u| u.1).sum();
        let buffers: usize = self.models.values().map(|m| m.bytes).sum();
        format!("textures={} tex_mb={} models={} buf_mb={} uploads={}", self.shared_use.len(), tex >> 20, self.models.len(), buffers >> 20, self.uploads.len())
    }

    /// Lets go of the models no view has drawn for a while, longest unused first, and of the
    /// textures only they held, while more is on the card than the budget allows. They load
    /// again when the camera comes back to them.
    unsafe fn trim(&mut self, gl: &glow::Context) {
        /// What was drawn this recently stays, whatever the budget.
        const KEEP_SECONDS: f32 = 8.0;
        let now = self.now();
        let budget = if self.model_memory > 0 { self.model_memory } else { self.gpu_auto };
        if now - self.last_trim < 0.5 || budget == 0 || self.gpu_bytes <= budget {
            return;
        }
        self.last_trim = now;
        // A little at a time: letting go of much at once stalls the driver for a frame.
        const MODELS_AT_ONCE: usize = 48;
        let goal = budget / 10 * 9;
        let mut old: Vec<((u32, u8), f32)> = self.models.iter().filter(|(_, m)| now - m.used > KEEP_SECONDS).map(|(k, m)| (*k, m.used)).collect();
        old.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (key, _) in old.into_iter().take(MODELS_AT_ONCE) {
            if self.gpu_bytes <= goal {
                break;
            }
            let Some(m) = self.models.remove(&key) else { continue };
            gl.delete_vertex_array(m.vao);
            gl.delete_buffer(m.vbo);
            gl.delete_buffer(m.ebo);
            self.gpu_bytes = self.gpu_bytes.saturating_sub(m.bytes);
            for name in &m.textures {
                let Some(u) = self.shared_use.get_mut(name) else { continue };
                u.0 = u.0.saturating_sub(1);
                if u.0 == 0 {
                    let size = u.1;
                    self.shared_use.remove(name);
                    if let Some((t, _)) = self.shared.remove(name) {
                        gl.delete_texture(t);
                    }
                    self.gpu_bytes = self.gpu_bytes.saturating_sub(size);
                }
            }
            if !self.models.keys().any(|&(mid, _)| mid == key.0) {
                self.occluders.remove(&key.0);
            }
            self.evicted.push(key);
        }
    }

    /// The off-screen image of a view, made anew when the view changes size.
    unsafe fn target(&mut self, gl: &glow::Context, key: u8, w: i32, h: i32) -> Result<Target, String> {
        if let Some(t) = self.targets.get(&key).filter(|t| t.size == [w, h]) {
            return Ok(*t);
        }
        if let Some(old) = self.targets.remove(&key) {
            gl.delete_framebuffer(old.fbo);
            gl.delete_texture(old.color);
            gl.delete_texture(old.depth);
        }
        let color = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(color));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        set_filter(gl, glow::TEXTURE_2D, glow::LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE);
        let depth = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(depth));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, w, h, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(None));
        set_filter(gl, glow::TEXTURE_2D, glow::NEAREST, glow::NEAREST, glow::CLAMP_TO_EDGE);
        let fbo = gl.create_framebuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color), 0);
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(depth), 0);
        if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            gl.delete_framebuffer(fbo);
            gl.delete_texture(color);
            gl.delete_texture(depth);
            return Err("framebuffer incomplete".into());
        }
        let t = Target { fbo, color, depth, size: [w, h] };
        self.targets.insert(key, t);
        Ok(t)
    }

    /// The texture ambient occlusion of a view is worked out in, made anew when the view changes size.
    unsafe fn occlusion_target(&mut self, gl: &glow::Context, key: u8, w: i32, h: i32) -> Result<OcclusionTarget, String> {
        if let Some(t) = self.occlusion_targets.get(&key).filter(|t| t.size == [w, h]) {
            return Ok(*t);
        }
        if let Some(old) = self.occlusion_targets.remove(&key) {
            gl.delete_framebuffer(old.fbo);
            gl.delete_texture(old.texture);
        }
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RG16F as i32, w, h, 0, glow::RG, glow::FLOAT, glow::PixelUnpackData::Slice(None));
        set_filter(gl, glow::TEXTURE_2D, glow::NEAREST, glow::NEAREST, glow::CLAMP_TO_EDGE);
        let fbo = gl.create_framebuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
        if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            gl.delete_framebuffer(fbo);
            gl.delete_texture(texture);
            return Err("framebuffer incomplete".into());
        }
        let t = OcclusionTarget { fbo, texture, size: [w, h] };
        self.occlusion_targets.insert(key, t);
        Ok(t)
    }

    /// Renders what casts shadows from the sun into the depth map.
    unsafe fn draw_shadows(&mut self, gl: &glow::Context, f: &Frame, light: &[f32; 16], program: glow::Program, back: Option<glow::Framebuffer>) -> Result<(), String> {
        let size = if self.shadow_size >= 512 { self.shadow_size.min(self.max_tex.max(512)) } else { 4096 };
        if self.shadow_alloc != size {
            if let Some(t) = self.shadow_map.take() {
                gl.delete_texture(t);
            }
            if let Some(f) = self.shadow_fbo.take() {
                gl.delete_framebuffer(f);
            }
            self.shadow_alloc = size;
        }
        #[allow(non_snake_case)]
        let SIZE = size;
        if self.shadow_fbo.is_none() {
            let t = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, SIZE, SIZE, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(None));
            set_filter(gl, glow::TEXTURE_2D, glow::LINEAR, glow::LINEAR, glow::CLAMP_TO_EDGE);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL as i32);
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(t), 0);
            gl.draw_buffer(glow::NONE);
            gl.read_buffer(glow::NONE);
            self.shadow_map = Some(t);
            self.shadow_fbo = Some(fbo);
            if self.shadow_buffer.is_none() {
                self.shadow_buffer = Some(gl.create_buffer()?);
            }
        }
        let mut viewport = [0i32; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
        let scissor = gl.is_enabled(glow::SCISSOR_TEST);
        gl.disable(glow::SCISSOR_TEST);
        gl.bind_framebuffer(glow::FRAMEBUFFER, self.shadow_fbo);
        gl.viewport(0, 0, SIZE, SIZE);
        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LEQUAL);
        gl.depth_mask(true);
        gl.disable(glow::BLEND);
        gl.disable(glow::CULL_FACE);
        gl.clear_depth_f32(1.0);
        gl.clear(glow::DEPTH_BUFFER_BIT);
        gl.use_program(Some(program));
        let uniforms = Arc::clone(&self.programs.as_ref().unwrap().uniforms);
        let u = |n: &str| uniforms.get(&program).and_then(|m| m.get(n)).copied();
        gl.uniform_matrix_4_f32_slice(u("u_vp").as_ref(), false, light);
        gl.uniform_3_f32_slice(u("u_cam").as_ref(), &[0.0; 3]);
        gl.uniform_1_i32(u("u_conform").as_ref(), 0);
        gl.uniform_1_i32(u("u_tex").as_ref(), 0);
        gl.uniform_3_f32_slice(u("u_eye").as_ref(), &f.view.eye);
        let textured = u("u_textured");
        gl.active_texture(glow::TEXTURE0);
        let buffer = self.shadow_buffer.unwrap();
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&f.objects.shadow_instances), glow::STREAM_DRAW);
        for (key, first, count) in f.objects.shadow_groups.iter() {
            // Road parts and decals are laid on the ground when drawn; as they stand in the model
            // they would throw shadows from above it.
            let Some(m) = self.models.get(key).filter(|m| !m.water && !m.conform && !m.decal && m.passes & (PASS_OPAQUE | PASS_DECAL) != 0) else { continue };
            gl.bind_vertex_array(Some(m.vao));
            Self::bind_mesh_instances(gl, buffer, *first);
            for ((start, n, tex, _), pass) in m.batches.iter().zip(&m.batch_pass) {
                // Glass and overlays let the sun through.
                if *pass != PASS_OPAQUE && *pass != PASS_DECAL {
                    continue;
                }
                gl.bind_texture(glow::TEXTURE_2D, *tex);
                gl.uniform_1_i32(textured.as_ref(), tex.is_some() as i32);
                gl.draw_elements_instanced(glow::TRIANGLES, *n as i32, glow::UNSIGNED_INT, (*start * 4) as i32, *count as i32);
            }
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, back);
        gl.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        if scissor {
            gl.enable(glow::SCISSOR_TEST);
        }
        Ok(())
    }

    /// Draws one view; called inside the egui paint callback.
    pub unsafe fn paint(&mut self, gl: &glow::Context, f: &Frame) {
        if let Err(e) = self.init(gl).and_then(|_| self.process_uploads(gl)) {
            self.error = Some(e);
            return;
        }
        let Some(p) = &self.programs else { return };
        let (Some(height), Some(mask)) = (self.height, self.mask) else { return };
        let (terrain, outside_prog, water, mesh_prog, shadow_prog, impostor_prog, sky, post, ao_prog) = (p.terrain, p.outside, p.water, p.mesh, p.shadow, p.impostor, p.sky, p.post, p.occlusion);
        let uniforms = Arc::clone(&p.uniforms);
        // Far from the middle of the map, a position in metres keeps about half a millimetre
        // in 32 bits, and the matrix loses more taking the camera's thousands of metres away
        // again. A quay and the ground a few millimetres under it then took turns in front as
        // the camera moved. Measured from the camera, positions stay small and exact.
        let (vp, cam) = match eye_relative(&f.view.vp, f.view.eye) {
            Some((m, _)) => (m, f.view.eye),
            None => (f.view.vp, [0.0; 3]),
        };
        // Where the interface is being drawn; the view goes back there when it is finished.
        let screen = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
        self.touch(&f.objects.groups);
        self.touch(&f.objects.preview_groups);
        self.touch(&f.objects.shadow_groups);
        self.trim(gl);
        let mut stats = Stats { models: self.models.len() as u32, ..Default::default() };
        let active_light = f.light.filter(|_| !f.objects.shadow_groups.is_empty());
        self.shadow_valid = false;
        if let Some(light) = &active_light {
            let ptr = Arc::as_ptr(&f.objects.shadow_instances);
            if self.shadow_drawn != Some(ptr) || self.shadow_light.as_ref() != Some(light) {
                self.shadow_light = Some(*light);
                if let Err(e) = self.draw_shadows(gl, f, light, shadow_prog, screen) {
                    self.error = Some(e);
                }
                self.shadow_drawn = Some(ptr);
            }
            self.shadow_valid = self.shadow_map.is_some();
        }

        // Ambient occlusion and edge smoothing work on a finished image, so the view is drawn
        // off screen first, larger than shown when it is to be scaled down.
        let mut area = [0i32; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut area);
        let clipped = gl.is_enabled(glow::SCISSOR_TEST);
        let scale = match f.smoothing {
            2 => 1.5,
            3 => 2.0,
            _ => 1.0,
        };
        let (tw, th) = (((area[2] as f32 * scale) as i32).clamp(1, self.max_tex.max(1)), ((area[3] as f32 * scale) as i32).clamp(1, self.max_tex.max(1)));
        let target = if f.ao > 0 || f.smoothing > 0 { self.target(gl, f.viewport_key, tw, th).ok() } else { None };
        if let Some(t) = &target {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(t.fbo));
            gl.viewport(0, 0, t.size[0], t.size[1]);
            gl.disable(glow::SCISSOR_TEST);
        }
        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LEQUAL);
        gl.depth_mask(true);
        gl.clear_depth_f32(1.0);
        gl.clear_color(0.60, 0.70, 0.82, 1.0);
        gl.clear(glow::DEPTH_BUFFER_BIT | glow::COLOR_BUFFER_BIT);
        gl.disable(glow::CULL_FACE);
        gl.disable(glow::BLEND);

        let mc = &f.map_config;
        let u = |prog: glow::Program, n: &str| uniforms.get(&prog).and_then(|m| m.get(n)).copied();
        let light_uniforms = |prog: glow::Program| {
            let l = &f.lighting;
            gl.uniform_3_f32_slice(u(prog, "u_sun").as_ref(), &l.sun);
            gl.uniform_3_f32_slice(u(prog, "u_sun_col").as_ref(), &l.sun_color);
            gl.uniform_3_f32_slice(u(prog, "u_amb").as_ref(), &l.ambient);
            gl.uniform_1_f32(u(prog, "u_fog").as_ref(), l.fog);
            gl.uniform_1_f32(u(prog, "u_haze_dist").as_ref(), mc.haze_dist_coef);
            gl.uniform_1_f32(u(prog, "u_haze_fog").as_ref(), mc.haze_fog_coef);
            gl.uniform_1_f32(u(prog, "u_vol_fog_offset").as_ref(), mc.vol_fog_offset);
            gl.uniform_1_f32(u(prog, "u_fog_sea").as_ref(), f.sea);
            gl.uniform_1_f32(u(prog, "u_exposure").as_ref(), l.exposure);
            gl.uniform_1_f32(u(prog, "u_time").as_ref(), f.time);
        };
        let env_tex = self.env_tex.filter(|_| mc.use_env_texture);
        let atmo_tex = self.atmosphere_tex.filter(|_| mc.use_atmosphere_texture);
        let water_env_uniforms = |prog: glow::Program, env_unit: u32, can_bind: bool| {
            gl.uniform_1_f32(u(prog, "u_wave_amp").as_ref(), mc.wave_amplitude);
            gl.uniform_1_f32(u(prog, "u_wave_freq").as_ref(), mc.wave_frequency);
            gl.uniform_1_i32(u(prog, "u_wave_octaves").as_ref(), mc.wave_octaves);
            gl.uniform_1_f32(u(prog, "u_wave_persist").as_ref(), mc.wave_persistence);
            gl.uniform_3_f32_slice(u(prog, "u_water_deep").as_ref(), &mc.ocean.deep_color);
            gl.uniform_3_f32_slice(u(prog, "u_foam_color").as_ref(), &mc.ocean.foam_color);
            gl.uniform_1_f32(u(prog, "u_water_sun_pow").as_ref(), mc.ocean.sun_power);
            gl.uniform_1_f32(u(prog, "u_water_sun_inf").as_ref(), mc.ocean.sun_influence);
            gl.uniform_1_f32(u(prog, "u_water_grey").as_ref(), mc.ocean.grey_modifier);
            if can_bind && env_tex.is_some() {
                gl.active_texture(glow::TEXTURE0 + env_unit);
                gl.bind_texture(glow::TEXTURE_2D, env_tex);
                gl.uniform_1_i32(u(prog, "u_env_tex").as_ref(), env_unit as i32);
                gl.uniform_1_i32(u(prog, "u_has_env").as_ref(), 1);
            } else {
                gl.uniform_1_i32(u(prog, "u_has_env").as_ref(), 0);
            }
        };
        if !f.view.ortho {
            gl.depth_mask(false);
            gl.disable(glow::DEPTH_TEST);
            gl.use_program(Some(sky));
            light_uniforms(sky);
            let v = &f.view;
            gl.uniform_3_f32_slice(u(sky, "u_f").as_ref(), &v.forward);
            gl.uniform_3_f32_slice(u(sky, "u_r").as_ref(), &v.right);
            gl.uniform_3_f32_slice(u(sky, "u_u").as_ref(), &v.up);
            gl.uniform_2_f32(u(sky, "u_t").as_ref(), v.tan_half_fov * v.aspect, v.tan_half_fov);
            gl.uniform_1_f32(u(sky, "u_stars").as_ref(), mc.stars_intensity);
            gl.uniform_1_f32(u(sky, "u_overcast").as_ref(), mc.overcast);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, atmo_tex.or(self.palette));
            gl.uniform_1_i32(u(sky, "u_atmo_tex").as_ref(), 0);
            gl.uniform_1_i32(u(sky, "u_has_atmo").as_ref(), atmo_tex.is_some() as i32);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, env_tex.or(self.palette));
            gl.uniform_1_i32(u(sky, "u_env_tex").as_ref(), 1);
            gl.uniform_1_i32(u(sky, "u_has_env").as_ref(), env_tex.is_some() as i32);
            gl.bind_vertex_array(self.quad_vao);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_mask(true);
        }
        // Terrain.
        gl.use_program(Some(terrain));
        light_uniforms(terrain);
        gl.uniform_matrix_4_f32_slice(u(terrain, "u_vp").as_ref(), false, &vp);
        gl.uniform_3_f32_slice(u(terrain, "u_cam").as_ref(), &cam);
        gl.uniform_1_f32(u(terrain, "u_surface_range").as_ref(), f.surface_range);
        gl.uniform_1_f32(u(terrain, "u_full_detail_dist").as_ref(), mc.full_detail_dist);
        gl.uniform_1_f32(u(terrain, "u_parallax").as_ref(), f.parallax);
        gl.uniform_1_f32(u(terrain, "u_blend_sharp").as_ref(), f.blend_sharp);
        gl.uniform_1_i32(u(terrain, "u_height_blend").as_ref(), mc.height_blending as i32);
        gl.uniform_1_i32(u(terrain, "u_bicubic").as_ref(), mc.bicubic as i32);
        gl.uniform_1_f32(u(terrain, "u_sat_norm_start").as_ref(), mc.sat_norm_start);
        gl.uniform_1_f32(u(terrain, "u_sat_norm_end").as_ref(), mc.sat_norm_end);
        gl.uniform_1_f32(u(terrain, "u_terrain_norm_power").as_ref(), mc.terrain_norm_power);
        gl.uniform_1_f32(u(terrain, "u_wet_floor").as_ref(), mc.ocean.wet_floor);
        gl.uniform_1_i32(u(terrain, "u_game").as_ref(), f.game as i32);
        gl.uniform_1_i32(u(terrain, "u_pixels").as_ref(), f.pixels as i32);
        gl.uniform_2_f32(u(terrain, "u_size").as_ref(), self.size[0], self.size[1]);
        gl.uniform_1_f32(u(terrain, "u_cell").as_ref(), self.cell);
        gl.uniform_1_f32(u(terrain, "u_world").as_ref(), f.world);
        gl.uniform_3_f32(u(terrain, "u_eye").as_ref(), f.view.eye[0], f.view.eye[1], f.view.eye[2]);
        gl.uniform_1_f32_slice(u(terrain, "u_range").as_ref(), &f.ranges);
        let mode = Shading::ALL.iter().position(|s| *s == f.shading).unwrap_or(0) as i32;
        gl.uniform_1_i32(u(terrain, "u_mode").as_ref(), mode);
        gl.uniform_1_i32(u(terrain, "u_ortho").as_ref(), f.view.ortho as i32);
        gl.uniform_1_i32(u(terrain, "u_has_sat").as_ref(), self.has_sat as i32);
        gl.uniform_4_f32_slice(u(terrain, "u_detail_rect").as_ref(), &self.detail_rect);
        gl.uniform_2_f32(u(terrain, "u_mask_size").as_ref(), self.mask_size[0], self.mask_size[1]);
        gl.uniform_1_f32(u(terrain, "u_tile").as_ref(), f.tile);
        gl.uniform_1_f32(u(terrain, "u_sea").as_ref(), f.sea);
        gl.uniform_1_f32(u(terrain, "u_tide").as_ref(), f.tide);
        gl.uniform_1_f32(u(terrain, "u_waves").as_ref(), f.sea_waves);
        gl.uniform_1_f32(u(terrain, "u_time").as_ref(), f.time);
        gl.uniform_1_i32(u(terrain, "u_has_sea").as_ref(), (f.show_water && f.height_range[0] < f.sea + f.tide + f.sea_waves) as i32);
        gl.uniform_2_f32(u(terrain, "u_height_range").as_ref(), f.height_range[0], f.height_range[1]);
        gl.uniform_4_f32(u(terrain, "u_grid").as_ref(), f.grid[0], f.grid[1], f.grid[2], 0.0);
        match f.brush {
            Some(b) => {
                gl.uniform_4_f32(u(terrain, "u_brush").as_ref(), b.x, b.z, b.radius, b.falloff);
                gl.uniform_4_f32(u(terrain, "u_brush_color").as_ref(), b.color[0], b.color[1], b.color[2], 1.0);
                gl.uniform_1_i32(u(terrain, "u_brush_shape").as_ref(), b.shape);
            }
            None => gl.uniform_4_f32(u(terrain, "u_brush").as_ref(), 0.0, 0.0, 0.0, 0.0),
        }
        let bind = |unit: u32, target: u32, tex: Option<glow::Texture>, name: &str| {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(target, tex);
            gl.uniform_1_i32(u(terrain, name).as_ref(), unit as i32);
        };
        bind(0, glow::TEXTURE_2D, Some(height), "u_height");
        bind(1, glow::TEXTURE_2D, Some(mask), "u_mask");
        bind(2, glow::TEXTURE_2D, self.sat.or(self.palette), "u_sat");
        bind(3, glow::TEXTURE_2D, self.detail.or(self.palette), "u_detail");
        bind(4, glow::TEXTURE_2D, self.palette, "u_palette");
        bind(5, glow::TEXTURE_2D_ARRAY, self.layers, "u_layers");
        // Samplers of different types may not share a unit, so the shadow map always has its own.
        bind(6, glow::TEXTURE_2D, self.shadow_map, "u_shadow");
        bind(7, glow::TEXTURE_2D, self.holes.or(Some(mask)), "u_holes");
        bind(8, glow::TEXTURE_2D_ARRAY, self.layer_normals, "u_layer_normals");
        bind(9, glow::TEXTURE_2D, self.flow.or(self.palette), "u_flow");
        bind(10, glow::TEXTURE_2D, self.density.or(self.palette), "u_density");
        let mid_tex = self.mid_detail_tex.filter(|_| mc.use_mid_detail);
        let tnorm_tex = self.terrain_normal_tex.filter(|_| mc.use_terrain_normal);
        bind(11, glow::TEXTURE_2D, mid_tex.or(self.palette), "u_mid_detail");
        bind(12, glow::TEXTURE_2D, tnorm_tex.or(self.palette), "u_terrain_normal");
        bind(13, glow::TEXTURE_2D, self.loot_heat.or(self.palette), "u_loot");
        gl.uniform_1_i32(u(terrain, "u_has_mid_detail").as_ref(), mid_tex.is_some() as i32);
        gl.uniform_1_i32(u(terrain, "u_has_terrain_normal").as_ref(), tnorm_tex.is_some() as i32);
        gl.uniform_1_i32(u(terrain, "u_has_flow").as_ref(), self.flow.is_some() as i32);
        gl.uniform_1_i32(u(terrain, "u_has_density").as_ref(), self.density.is_some() as i32);
        gl.uniform_1_i32(u(terrain, "u_has_loot").as_ref(), (f.loot_heat && self.loot_heat.is_some()) as i32);
        gl.uniform_1_i32(u(terrain, "u_has_holes").as_ref(), self.holes.is_some() as i32);
        gl.uniform_1_i32(u(terrain, "u_has_shadow").as_ref(), self.shadow_valid as i32);
        gl.uniform_1_f32(u(terrain, "u_bias").as_ref(), f.shadow_bias);
        if let (Some(l), true) = (&active_light, self.shadow_valid) {
            gl.uniform_matrix_4_f32_slice(u(terrain, "u_light").as_ref(), false, l);
        }
        gl.bind_vertex_array(self.patch_vao);
        gl.bind_buffer(glow::ARRAY_BUFFER, self.patch_instances);
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&f.patches), glow::STREAM_DRAW);
        if f.wireframe {
            gl.polygon_mode(glow::FRONT_AND_BACK, glow::LINE);
        }
        gl.draw_elements_instanced(glow::TRIANGLES, self.index_count, glow::UNSIGNED_INT, 0, f.patches.len() as i32);
        if f.wireframe {
            gl.polygon_mode(glow::FRONT_AND_BACK, glow::FILL);
        }
        stats.patches = f.patches.len() as u32;
        stats.triangles += (f.patches.len() as u64) * (self.index_count as u64 / 3);
        stats.draw_calls += 1;

        // Outside terrain beyond the map edges (`OutsideTerrain`).
        if mc.outside_enabled && matches!(f.shading, Shading::Lit | Shading::Satellite) && self.outside_vao.is_some() {
            gl.use_program(Some(outside_prog));
            light_uniforms(outside_prog);
            gl.uniform_matrix_4_f32_slice(u(outside_prog, "u_vp").as_ref(), false, &vp);
            gl.uniform_3_f32_slice(u(outside_prog, "u_cam").as_ref(), &cam);
            gl.uniform_2_f32(u(outside_prog, "u_size").as_ref(), self.size[0], self.size[1]);
            gl.uniform_1_f32(u(outside_prog, "u_cell").as_ref(), self.cell);
            gl.uniform_1_f32(u(outside_prog, "u_world").as_ref(), f.world);
            gl.uniform_1_i32(u(outside_prog, "u_outside_synth").as_ref(), mc.outside_synth as i32);
            gl.uniform_3_f32(u(outside_prog, "u_eye").as_ref(), f.view.eye[0], f.view.eye[1], f.view.eye[2]);
            gl.uniform_1_f32(u(outside_prog, "u_tile").as_ref(), f.tile);
            gl.uniform_1_f32(u(outside_prog, "u_surface_range").as_ref(), f.surface_range);
            gl.uniform_1_f32(u(outside_prog, "u_full_detail_dist").as_ref(), mc.full_detail_dist);
            gl.uniform_1_f32(u(outside_prog, "u_sea").as_ref(), f.sea);
            gl.uniform_1_f32(u(outside_prog, "u_tide").as_ref(), f.tide);
            gl.uniform_1_f32(u(outside_prog, "u_waves").as_ref(), f.sea_waves);
            gl.uniform_1_f32(u(outside_prog, "u_wet_floor").as_ref(), mc.ocean.wet_floor);
            gl.uniform_1_i32(u(outside_prog, "u_has_sea").as_ref(), f.show_water as i32);
            gl.uniform_1_i32(u(outside_prog, "u_ortho").as_ref(), f.view.ortho as i32);
            gl.uniform_1_i32(u(outside_prog, "u_mode").as_ref(), mode);
            let bind_out = |unit: u32, tex: Option<glow::Texture>, name: &str| {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, tex.or(self.palette));
                gl.uniform_1_i32(u(outside_prog, name).as_ref(), unit as i32);
            };
            bind_out(0, Some(height), "u_height");
            bind_out(1, self.outside_sat_tex, "u_outside_sat");
            bind_out(2, self.outside_tex, "u_outside_tex");
            bind_out(3, self.outside_nopx_tex, "u_outside_nopx");
            gl.uniform_1_i32(u(outside_prog, "u_has_outside_sat").as_ref(), self.outside_sat_tex.is_some() as i32);
            gl.uniform_1_i32(u(outside_prog, "u_has_outside_tex").as_ref(), self.outside_tex.is_some() as i32);
            gl.uniform_1_i32(u(outside_prog, "u_has_outside_nopx").as_ref(), self.outside_nopx_tex.is_some() as i32);
            gl.bind_vertex_array(self.outside_vao);
            if f.wireframe {
                gl.polygon_mode(glow::FRONT_AND_BACK, glow::LINE);
            }
            gl.draw_elements(glow::TRIANGLES, self.outside_indices, glow::UNSIGNED_INT, 0);
            if f.wireframe {
                gl.polygon_mode(glow::FRONT_AND_BACK, glow::FILL);
            }
            stats.triangles += self.outside_indices as u64 / 3;
            stats.draw_calls += 1;
        }

        // Objects.
        gl.active_texture(glow::TEXTURE0);
        gl.use_program(Some(mesh_prog));
        light_uniforms(mesh_prog);
        water_env_uniforms(mesh_prog, 17, self.max_tex_units >= 18);
        gl.uniform_matrix_4_f32_slice(u(mesh_prog, "u_vp").as_ref(), false, &vp);
        gl.uniform_3_f32_slice(u(mesh_prog, "u_cam").as_ref(), &cam);
        gl.uniform_3_f32(u(mesh_prog, "u_eye").as_ref(), f.view.eye[0], f.view.eye[1], f.view.eye[2]);
        gl.uniform_1_i32(u(mesh_prog, "u_ortho").as_ref(), f.view.ortho as i32);
        gl.uniform_1_i32(u(mesh_prog, "u_tex").as_ref(), 0);
        gl.uniform_1_f32(u(mesh_prog, "u_alpha").as_ref(), 1.0);
        gl.uniform_1_f32(u(mesh_prog, "u_clip_y").as_ref(), 1e9);
        for k in 1..=14u32 {
            gl.uniform_1_i32(u(mesh_prog, MATERIAL_UNIFORMS[k as usize - 1]).as_ref(), material_unit(k) as i32);
        }
        gl.uniform_1_f32(u(mesh_prog, "u_bias").as_ref(), f.shadow_bias);
        let f0_u = u(mesh_prog, "u_f0");
        gl.uniform_1_i32(u(mesh_prog, "u_shadow").as_ref(), 12);
        gl.active_texture(glow::TEXTURE12);
        gl.bind_texture(glow::TEXTURE_2D, self.shadow_map);
        gl.uniform_1_i32(u(mesh_prog, "u_has_shadow").as_ref(), self.shadow_valid as i32);
        if let (Some(l), true) = (&active_light, self.shadow_valid) {
            gl.uniform_matrix_4_f32_slice(u(mesh_prog, "u_light").as_ref(), false, l);
        }
        gl.active_texture(glow::TEXTURE0);
        let mode_u = u(mesh_prog, "u_mode");
        let pond_body_u = u(mesh_prog, "u_pond_body");
        let pond_fx_u = u(mesh_prog, "u_pond_fx");
        gl.uniform_1_i32(mode_u.as_ref(), 0);
        let (xf_u, xo_u) = (u(mesh_prog, "u_xf"), u(mesh_prog, "u_xo"));
        gl.uniform_1_i32(u(mesh_prog, "u_height").as_ref(), 1);
        gl.uniform_2_f32(u(mesh_prog, "u_size").as_ref(), self.size[0], self.size[1]);
        gl.uniform_1_f32(u(mesh_prog, "u_cell").as_ref(), self.cell);
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(height));
        gl.active_texture(glow::TEXTURE0);
        let conform_u = u(mesh_prog, "u_conform");
        let decal_lift_u = u(mesh_prog, "u_decal_lift");
        gl.uniform_1_i32(conform_u.as_ref(), 0);
        let textured = u(mesh_prog, "u_textured");
        if !f.objects.groups.is_empty() || !f.objects.preview_groups.is_empty() {
            let buffer = match self.mesh_instances.get(&f.viewport_key) {
                Some(b) => *b,
                None => {
                    let b = gl.create_buffer().unwrap();
                    self.mesh_instances.insert(f.viewport_key, b);
                    b
                }
            };
            if !f.objects.groups.is_empty() {
                let ptr = Arc::as_ptr(&f.objects.instances);
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
                if self.instances_uploaded.get(&f.viewport_key) != Some(&ptr) {
                    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&f.objects.instances), glow::STREAM_DRAW);
                    self.instances_uploaded.insert(f.viewport_key, ptr);
                }
            }
            let preview_buf = self.preview_instances.unwrap();
            if !f.objects.preview_groups.is_empty() {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(preview_buf));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&f.objects.preview_instances), glow::STREAM_DRAW);
            }
            let (mc_u, power_u, cut_u, top_u, decal_u) = (u(mesh_prog, "u_mc"), u(mesh_prog, "u_power"), u(mesh_prog, "u_cut"), u(mesh_prog, "u_top"), u(mesh_prog, "u_decal"));
            let inv_u = u(mesh_prog, "u_inv");
            gl.uniform_1_f32(cut_u.as_ref(), 0.0);
            gl.uniform_3_f32(top_u.as_ref(), -1.0, 0.0, 0.0);
            // Resolve loaded models once before the 6-pass loop instead of hashing `self.models` 6x per group.
            let mut resolved: Vec<(&Model, glow::Buffer, u32, u32)> = Vec::with_capacity(f.objects.groups.len() + f.objects.preview_groups.len());
            for (key, first, count) in f.objects.groups.iter() {
                if let Some(m) = self.models.get(key) {
                    resolved.push((m, buffer, *first, *count));
                }
            }
            for (key, first, count) in f.objects.preview_groups.iter() {
                if let Some(m) = self.models.get(key) {
                    resolved.push((m, preview_buf, *first, *count));
                }
            }
            for &(m, _, _, count) in &resolved {
                stats.triangles += m.triangles as u64 * count as u64;
                stats.mesh_instances += count;
            }
            // Track currently bound textures per material slot to avoid redundant driver calls.
            let mut bound_tex: [Option<glow::Texture>; 15] = [None; 15];
            // Solid surfaces first, then what blends over them: decals, glass and overlays, water.
            // Roads on the ground blend into it before anything else does, so that the decals
            // laid on them show, as in the game.
            let layers = [(PASS_OPAQUE, None), (PASS_DECAL, Some(true)), (PASS_BLEND, Some(true)), (PASS_DECAL, Some(false)), (PASS_BLEND, Some(false)), (PASS_WATER, None)];
            for (pass, roads) in layers {
                if pass != PASS_OPAQUE {
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                    gl.depth_mask(false);
                }
                if pass == PASS_DECAL || pass == PASS_BLEND {
                    gl.enable(glow::POLYGON_OFFSET_FILL);
                    gl.polygon_offset(-2.0, -2.0);
                } else {
                    gl.disable(glow::POLYGON_OFFSET_FILL);
                }
                gl.uniform_1_i32(decal_u.as_ref(), (pass == PASS_DECAL || pass == PASS_BLEND) as i32);
                for &(m, inst_buf, first, count) in &resolved {
                    if m.passes & pass == 0 {
                        continue;
                    }
                    if roads.is_some_and(|r| m.road != r) {
                        continue;
                    }
                    gl.bind_vertex_array(Some(m.vao));
                    Self::bind_mesh_instances(gl, inst_buf, first);
                    gl.uniform_1_i32(conform_u.as_ref(), if m.decal && m.conform { 2 } else { m.conform as i32 });
                    gl.uniform_1_f32(decal_lift_u.as_ref(), m.decal_lift);
                    for (((start, n, tex, mat), batch_pass), flip) in m.batches.iter().zip(&m.batch_pass).zip(&m.batch_inv) {
                        if *batch_pass != pass {
                            continue;
                        }
                        match mat {
                            _ if pass == PASS_WATER => {
                                gl.uniform_1_i32(mode_u.as_ref(), 3);
                                let lk = m.water_look;
                                gl.uniform_4_f32(pond_body_u.as_ref(), lk.body[0], lk.body[1], lk.body[2], lk.clear);
                                gl.uniform_2_f32(pond_fx_u.as_ref(), lk.wave, lk.tex_blend);
                                if bound_tex[0] != *tex {
                                    gl.active_texture(glow::TEXTURE0);
                                    gl.bind_texture(glow::TEXTURE_2D, *tex);
                                    bound_tex[0] = *tex;
                                }
                            }
                            Some(mt) => {
                                gl.uniform_1_i32(mode_u.as_ref(), mt.mode);
                                gl.uniform_4_f32_slice(xf_u.as_ref(), &mt.xf);
                                gl.uniform_3_f32_slice(xo_u.as_ref(), &mt.xo);
                                gl.uniform_1_f32(f0_u.as_ref(), mt.reflectance);
                                gl.uniform_3_f32_slice(mc_u.as_ref(), &mt.colors);
                                gl.uniform_4_f32_slice(inv_u.as_ref(), &mt.inv);
                                gl.uniform_1_f32(power_u.as_ref(), mt.power);
                                gl.uniform_1_f32(cut_u.as_ref(), mt.alpha_test);
                                gl.uniform_3_f32_slice(top_u.as_ref(), &mt.top);
                                if pass == PASS_BLEND {
                                    let additive = mt.blend == forest_core::model3d::Blend::Add;
                                    gl.blend_func(glow::SRC_ALPHA, if additive { glow::ONE } else { glow::ONE_MINUS_SRC_ALPHA });
                                }
                                // Bind only the material texture slots actually sampled by `mt.mode`.
                                let slots: &[u32] = match mt.mode {
                                    1 => &[1, 2, 3, 4, 5],
                                    4 | 6 => &[1, 3],
                                    5 => &[],
                                    _ => &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
                                };
                                for &k in slots {
                                    let want = Some(mt.maps[k as usize]);
                                    if bound_tex[k as usize] != want {
                                        gl.active_texture(glow::TEXTURE0 + material_unit(k));
                                        gl.bind_texture(glow::TEXTURE_2D, want);
                                        bound_tex[k as usize] = want;
                                    }
                                }
                                let want0 = Some(mt.maps[0]);
                                if bound_tex[0] != want0 {
                                    gl.active_texture(glow::TEXTURE0);
                                    gl.bind_texture(glow::TEXTURE_2D, want0);
                                    bound_tex[0] = want0;
                                }
                            }
                            None => {
                                gl.uniform_1_i32(mode_u.as_ref(), 0);
                                gl.uniform_1_f32(cut_u.as_ref(), 0.0);
                                gl.uniform_4_f32_slice(inv_u.as_ref(), flip);
                                if bound_tex[0] != *tex {
                                    gl.active_texture(glow::TEXTURE0);
                                    gl.bind_texture(glow::TEXTURE_2D, *tex);
                                    bound_tex[0] = *tex;
                                }
                            }
                        }
                        gl.uniform_1_i32(textured.as_ref(), tex.is_some() as i32);
                        gl.draw_elements_instanced(glow::TRIANGLES, *n as i32, glow::UNSIGNED_INT, (*start * 4) as i32, count as i32);
                        stats.draw_calls += 1;
                    }
                }
            }
            gl.active_texture(glow::TEXTURE0);
            gl.disable(glow::POLYGON_OFFSET_FILL);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
            gl.uniform_1_i32(decal_u.as_ref(), 0);
            gl.uniform_1_f32(cut_u.as_ref(), 0.0);
        }
        gl.uniform_1_i32(conform_u.as_ref(), 0);
        gl.uniform_1_i32(mode_u.as_ref(), 0);
        if !f.objects.boxes.is_empty() || !f.objects.preview_boxes.is_empty() {
            gl.bind_vertex_array(self.box_vao);
            Self::bind_mesh_instances(gl, self.box_instances.unwrap(), 0);
            gl.uniform_1_i32(textured.as_ref(), 0);
            if f.view.ortho {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                gl.uniform_1_f32(u(mesh_prog, "u_alpha").as_ref(), 0.55);
            }
            for slice in [&f.objects.boxes[..], &f.objects.preview_boxes[..]] {
                if slice.is_empty() {
                    continue;
                }
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(slice), glow::STREAM_DRAW);
                gl.draw_elements_instanced(glow::TRIANGLES, 36, glow::UNSIGNED_INT, 0, (slice.len() / 16) as i32);
                stats.draw_calls += 1;
            }
            gl.disable(glow::BLEND);
            gl.uniform_1_f32(u(mesh_prog, "u_alpha").as_ref(), 1.0);
        }
        if !f.objects.impostors.is_empty() {
            gl.use_program(Some(impostor_prog));
            light_uniforms(impostor_prog);
            gl.uniform_matrix_4_f32_slice(u(impostor_prog, "u_vp").as_ref(), false, &vp);
            gl.uniform_3_f32_slice(u(impostor_prog, "u_cam").as_ref(), &cam);
            gl.uniform_3_f32(u(impostor_prog, "u_right").as_ref(), f.view.right[0], f.view.right[1], f.view.right[2]);
            gl.uniform_3_f32(u(impostor_prog, "u_eye").as_ref(), f.view.eye[0], f.view.eye[1], f.view.eye[2]);
            gl.uniform_1_i32(u(impostor_prog, "u_tex").as_ref(), 0);
            gl.bind_texture(glow::TEXTURE_2D_ARRAY, self.impostors);
            gl.bind_vertex_array(self.quad_vao);
            gl.bind_buffer(glow::ARRAY_BUFFER, self.impostor_instances);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&f.objects.impostors), glow::STREAM_DRAW);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, 32, 0);
            gl.vertex_attrib_divisor(1, 1);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, 32, 16);
            gl.vertex_attrib_divisor(2, 1);
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, (f.objects.impostors.len() / 8) as i32);
            // The quad VAO also draws water, without instancing.
            gl.vertex_attrib_divisor(1, 0);
            gl.vertex_attrib_divisor(2, 0);
            gl.disable_vertex_attrib_array(1);
            gl.disable_vertex_attrib_array(2);
            stats.triangles += (f.objects.impostors.len() / 8) as u64 * 2;
            stats.impostors = (f.objects.impostors.len() / 8) as u32;
            stats.draw_calls += 1;
        }

        if f.show_water && !matches!(f.shading, Shading::Mask | Shading::Height | Shading::Slope | Shading::Flow | Shading::Density) {
            let sea_reach = f.world * 4.0;
            let wave_margin = mc.wave_amplitude.abs() * 2.5 + 2.0;
            let sea_y = f.sea + f.tide;
            let sea_min = [f.view.eye[0] - sea_reach, sea_y - wave_margin, f.view.eye[2] - sea_reach];
            let sea_max = [f.view.eye[0] + sea_reach, sea_y + wave_margin, f.view.eye[2] + sea_reach];
            if !box_outside(&f.view.planes(), sea_min, sea_max) {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                gl.depth_mask(false);
                gl.use_program(Some(water));
                light_uniforms(water);
                water_env_uniforms(water, 1, true);
                gl.uniform_matrix_4_f32_slice(u(water, "u_vp").as_ref(), false, &vp);
                gl.uniform_3_f32_slice(u(water, "u_cam").as_ref(), &cam);
                gl.uniform_3_f32(u(water, "u_eye").as_ref(), f.view.eye[0], f.view.eye[1], f.view.eye[2]);
                gl.uniform_1_f32(u(water, "u_sea").as_ref(), f.sea);
                gl.uniform_1_f32(u(water, "u_waves").as_ref(), f.sea_waves);
                gl.uniform_1_f32(u(water, "u_tide").as_ref(), f.tide);
                gl.uniform_1_f32(u(water, "u_cell").as_ref(), self.cell);
                gl.uniform_2_f32(u(water, "u_size").as_ref(), self.size[0], self.size[1]);
                gl.uniform_3_f32_slice(u(water, "u_water_color").as_ref(), &mc.ocean.color);
                gl.uniform_1_f32(u(water, "u_water_extinct").as_ref(), mc.ocean.extinction);
                gl.uniform_1_f32(u(water, "u_foam_power").as_ref(), mc.ocean.foam_power);
                gl.uniform_1_f32(u(water, "u_water_norm_pow").as_ref(), mc.ocean.normal_power);
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(height));
                gl.uniform_1_i32(u(water, "u_height").as_ref(), 0);
                gl.uniform_4_f32(u(water, "u_area").as_ref(), 0.0, 0.0, sea_reach, sea_reach);
                gl.bind_vertex_array(self.sea_vao);
                gl.draw_elements(glow::TRIANGLES, self.sea_indices, glow::UNSIGNED_INT, 0);
                gl.depth_mask(true);
            }
        }
        if let Some(t) = target {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(self.quad_vao);
            // Ambient occlusion at half viewport resolution (4x fewer depth samples), then bilateral-blurred in POST_FS.
            let matrices = eye_relative(&f.view.vp, f.view.eye).filter(|_| !f.view.ortho && f.ao > 0);
            let (ow, oh) = ((area[2] / 2).max(1), (area[3] / 2).max(1));
            let occlusion = match matrices {
                Some(m) => self.occlusion_target(gl, f.viewport_key, ow, oh).ok().map(|o| (o, m)),
                None => None,
            };
            if let Some((o, (proj, inv))) = occlusion {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(o.fbo));
                gl.viewport(0, 0, o.size[0], o.size[1]);
                gl.disable(glow::SCISSOR_TEST);
                gl.use_program(Some(ao_prog));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(t.depth));
                gl.uniform_1_i32(u(ao_prog, "u_depth").as_ref(), 0);
                gl.uniform_2_f32(u(ao_prog, "u_texel").as_ref(), 1.0 / t.size[0] as f32, 1.0 / t.size[1] as f32);
                gl.uniform_1_i32(u(ao_prog, "u_ao").as_ref(), f.ao.min(32) as i32);
                gl.uniform_matrix_4_f32_slice(u(ao_prog, "u_proj").as_ref(), false, &proj);
                gl.uniform_matrix_4_f32_slice(u(ao_prog, "u_inv").as_ref(), false, &inv);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
            gl.viewport(area[0], area[1], area[2], area[3]);
            if clipped {
                gl.enable(glow::SCISSOR_TEST);
            }
            gl.use_program(Some(post));
            if let Some((o, _)) = occlusion {
                gl.active_texture(glow::TEXTURE1);
                gl.bind_texture(glow::TEXTURE_2D, Some(o.texture));
                gl.uniform_2_f32(u(post, "u_otexel").as_ref(), 1.0 / o.size[0] as f32, 1.0 / o.size[1] as f32);
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(t.color));
            gl.uniform_1_i32(u(post, "u_color").as_ref(), 0);
            gl.uniform_1_i32(u(post, "u_occl").as_ref(), 1);
            gl.uniform_2_f32(u(post, "u_texel").as_ref(), 1.0 / t.size[0] as f32, 1.0 / t.size[1] as f32);
            gl.uniform_1_i32(u(post, "u_fxaa").as_ref(), (f.smoothing > 0) as i32);
            gl.uniform_1_i32(u(post, "u_ao").as_ref(), occlusion.is_some() as i32);
            gl.uniform_1_f32(u(post, "u_ao_strength").as_ref(), 0.75);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
        gl.disable(glow::DEPTH_TEST);
        gl.enable(glow::BLEND);
        gl.bind_vertex_array(None);
        gl.use_program(None);
        self.stats = stats;
        if let Some(slot) = self.view_stats.get_mut(f.viewport_key as usize) {
            *slot = stats;
        }
    }
}

/// Parameters for rendering an isolated 3D building (and its visual proxies) inside a preview window.
pub struct ModelPreviewFrame {
    pub view: View,
    /// `(model_key, 16-float instance transform)` — building plus any furniture/fitting proxies.
    pub instances: Vec<((u32, u8), [f32; 16])>,
    pub clip_y: Option<f32>,
    /// Ground/floor plane under the building: `(center_x, floor_y, center_z, half_extent)`.
    pub floor: [f32; 4],
}

impl Renderer {
    /// Renders one or more GPU-loaded models (e.g. a building and its proxies) with daylight sky
    /// lighting, a depth-tested ground plane, and an optional horizontal clip plane.
    pub unsafe fn paint_model_preview(&mut self, gl: &glow::Context, f: &ModelPreviewFrame) {
        if let Err(e) = self.init(gl).and_then(|_| self.process_uploads(gl)) {
            self.error = Some(e);
            return;
        }
        let Some(p) = &self.programs else { return };
        let (mesh_prog, sky_prog) = (p.mesh, p.sky);
        let uniforms = Arc::clone(&p.uniforms);
        let now = self.now();
        for (key, _) in &f.instances {
            if let Some(m) = self.models.get_mut(key) {
                m.used = now;
            }
        }
        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LEQUAL);
        gl.depth_mask(true);
        gl.clear_depth_f32(1.0);
        gl.clear_color(0.55, 0.66, 0.78, 1.0);
        gl.clear(glow::DEPTH_BUFFER_BIT | glow::COLOR_BUFFER_BIT);
        gl.disable(glow::CULL_FACE);
        gl.disable(glow::BLEND);

        // Bright daylight with strong sky ambient so shaded walls and building interiors stay clearly readable.
        let sun = crate::camera::norm([0.35, 0.88, -0.32]);
        let sun_col = [0.55f32, 0.54, 0.50];
        let amb = [0.78f32, 0.80, 0.84];
        let exposure = 1.05f32;

        // Sky backdrop (same shader as the main 3D viewport).
        {
            let us = |n: &str| uniforms.get(&sky_prog).and_then(|m| m.get(n)).copied();
            gl.depth_mask(false);
            gl.disable(glow::DEPTH_TEST);
            gl.use_program(Some(sky_prog));
            gl.uniform_3_f32_slice(us("u_sun").as_ref(), &sun);
            gl.uniform_3_f32_slice(us("u_sun_col").as_ref(), &sun_col);
            gl.uniform_3_f32_slice(us("u_amb").as_ref(), &amb);
            gl.uniform_1_f32(us("u_fog").as_ref(), 0.0);
            gl.uniform_1_f32(us("u_exposure").as_ref(), exposure);
            gl.uniform_1_f32(us("u_time").as_ref(), 0.0);
            gl.uniform_3_f32_slice(us("u_f").as_ref(), &f.view.forward);
            gl.uniform_3_f32_slice(us("u_r").as_ref(), &f.view.right);
            gl.uniform_3_f32_slice(us("u_u").as_ref(), &f.view.up);
            gl.uniform_2_f32(us("u_t").as_ref(), f.view.tan_half_fov * f.view.aspect, f.view.tan_half_fov);
            gl.uniform_1_f32(us("u_stars").as_ref(), 0.0);
            gl.uniform_1_f32(us("u_overcast").as_ref(), 0.15);
            gl.uniform_1_i32(us("u_has_atmo").as_ref(), 0);
            gl.uniform_1_i32(us("u_has_env").as_ref(), 0);
            gl.bind_vertex_array(self.quad_vao);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_mask(true);
        }

        let u = |n: &str| uniforms.get(&mesh_prog).and_then(|m| m.get(n)).copied();
        gl.use_program(Some(mesh_prog));
        gl.uniform_3_f32_slice(u("u_sun").as_ref(), &sun);
        gl.uniform_3_f32_slice(u("u_sun_col").as_ref(), &sun_col);
        gl.uniform_3_f32_slice(u("u_amb").as_ref(), &amb);
        gl.uniform_1_f32(u("u_fog").as_ref(), 0.0);
        gl.uniform_1_f32(u("u_haze_dist").as_ref(), 0.0);
        gl.uniform_1_f32(u("u_haze_fog").as_ref(), 1.0);
        gl.uniform_1_f32(u("u_vol_fog_offset").as_ref(), 0.0);
        gl.uniform_1_f32(u("u_fog_sea").as_ref(), 0.0);
        gl.uniform_1_f32(u("u_exposure").as_ref(), exposure);
        gl.uniform_1_f32(u("u_time").as_ref(), 0.0);
        gl.uniform_1_i32(u("u_has_env").as_ref(), 0);
        gl.uniform_1_f32(u("u_wave_amp").as_ref(), 0.081);
        gl.uniform_1_f32(u("u_wave_freq").as_ref(), 9.0);
        gl.uniform_1_i32(u("u_wave_octaves").as_ref(), 6);
        gl.uniform_1_f32(u("u_wave_persist").as_ref(), 0.745);
        gl.uniform_3_f32(u("u_water_deep").as_ref(), 0.47, 0.53, 0.59);
        gl.uniform_3_f32(u("u_foam_color").as_ref(), 0.2667, 0.2667, 0.251);
        gl.uniform_1_f32(u("u_water_sun_pow").as_ref(), 256.0);
        gl.uniform_1_f32(u("u_water_sun_inf").as_ref(), 4.0);
        gl.uniform_1_f32(u("u_water_grey").as_ref(), 1.0);
        gl.uniform_matrix_4_f32_slice(u("u_vp").as_ref(), false, &f.view.vp);
        gl.uniform_3_f32_slice(u("u_cam").as_ref(), &[0.0; 3]);
        gl.uniform_3_f32(u("u_eye").as_ref(), f.view.eye[0], f.view.eye[1], f.view.eye[2]);
        gl.uniform_1_i32(u("u_tex").as_ref(), 0);
        gl.uniform_1_f32(u("u_alpha").as_ref(), 1.0);
        gl.uniform_1_f32(u("u_clip_y").as_ref(), 1e9);
        gl.uniform_1_i32(u("u_has_shadow").as_ref(), 0);
        gl.uniform_1_i32(u("u_conform").as_ref(), 0);
        gl.uniform_1_f32(u("u_decal_lift").as_ref(), 0.0);
        gl.uniform_1_i32(u("u_mode").as_ref(), 0);
        gl.uniform_1_i32(u("u_textured").as_ref(), 0);
        gl.uniform_1_f32(u("u_cut").as_ref(), 0.0);
        gl.uniform_1_i32(u("u_decal").as_ref(), 0);
        gl.uniform_3_f32(u("u_top").as_ref(), -1.0, 0.0, 0.0);

        // Depth-tested ground slab under the building so it never bleeds through walls.
        if let (Some(box_vao), Some(box_buf)) = (self.box_vao, self.box_instances) {
            let [fx, fy, fz, half] = f.floor;
            let sx = (half * 2.5).max(8.0);
            let slab: [f32; 16] = [
                sx, 0.0, 0.0, fx,
                0.0, 0.04, 0.0, fy - 0.025,
                0.0, 0.0, sx, fz,
                0.28, 0.30, 0.33, 0.95,
            ];
            gl.bind_vertex_array(Some(box_vao));
            Self::bind_mesh_instances(gl, box_buf, 0);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&slab), glow::STREAM_DRAW);
            gl.draw_elements_instanced(glow::TRIANGLES, 36, glow::UNSIGNED_INT, 0, 1);
        }

        if f.instances.is_empty() {
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            return;
        }

        gl.uniform_1_f32(u("u_clip_y").as_ref(), f.clip_y.unwrap_or(1e9));
        for k in 1..=14u32 {
            gl.uniform_1_i32(u(MATERIAL_UNIFORMS[k as usize - 1]).as_ref(), material_unit(k) as i32);
        }

        const PREVIEW_SLOT: u8 = 254;
        let buffer = match self.mesh_instances.get(&PREVIEW_SLOT) {
            Some(b) => *b,
            None => {
                let b = gl.create_buffer().unwrap();
                self.mesh_instances.insert(PREVIEW_SLOT, b);
                b
            }
        };
        let mut flat: Vec<f32> = Vec::with_capacity(f.instances.len() * 16);
        for (_, mat) in &f.instances {
            flat.extend_from_slice(mat);
        }
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes(&flat), glow::STREAM_DRAW);
        self.instances_uploaded.remove(&PREVIEW_SLOT);

        let (mode_u, xf_u, xo_u, f0_u) = (u("u_mode"), u("u_xf"), u("u_xo"), u("u_f0"));
        let (pond_body_u, pond_fx_u) = (u("u_pond_body"), u("u_pond_fx"));
        let (mc_u, power_u, cut_u, top_u, decal_u, inv_u, textured) = (
            u("u_mc"), u("u_power"), u("u_cut"), u("u_top"), u("u_decal"), u("u_inv"), u("u_textured"),
        );
        gl.uniform_1_f32(cut_u.as_ref(), 0.0);
        gl.uniform_3_f32(top_u.as_ref(), -1.0, 0.0, 0.0);

        for pass in [PASS_OPAQUE, PASS_DECAL, PASS_BLEND, PASS_WATER] {
            if pass != PASS_OPAQUE {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                gl.depth_mask(false);
            }
            if pass == PASS_DECAL || pass == PASS_BLEND {
                gl.enable(glow::POLYGON_OFFSET_FILL);
                gl.polygon_offset(-2.0, -2.0);
            } else {
                gl.disable(glow::POLYGON_OFFSET_FILL);
            }
            gl.uniform_1_i32(decal_u.as_ref(), (pass == PASS_DECAL || pass == PASS_BLEND) as i32);
            for (idx, (key, _)) in f.instances.iter().enumerate() {
                let Some(m) = self.models.get(key) else { continue };
                if m.passes & pass == 0 {
                    continue;
                }
                gl.bind_vertex_array(Some(m.vao));
                Self::bind_mesh_instances(gl, buffer, idx as u32);
                for (((start, n, tex, mat), batch_pass), flip) in m.batches.iter().zip(&m.batch_pass).zip(&m.batch_inv) {
                    if *batch_pass != pass {
                        continue;
                    }
                    match mat {
                        _ if pass == PASS_WATER => {
                            gl.uniform_1_i32(mode_u.as_ref(), 3);
                            let lk = m.water_look;
                            gl.uniform_4_f32(pond_body_u.as_ref(), lk.body[0], lk.body[1], lk.body[2], lk.clear);
                            gl.uniform_2_f32(pond_fx_u.as_ref(), lk.wave, lk.tex_blend);
                            gl.active_texture(glow::TEXTURE0);
                            gl.bind_texture(glow::TEXTURE_2D, *tex);
                        }
                        Some(mt) => {
                            gl.uniform_1_i32(mode_u.as_ref(), mt.mode);
                            gl.uniform_4_f32_slice(xf_u.as_ref(), &mt.xf);
                            gl.uniform_3_f32_slice(xo_u.as_ref(), &mt.xo);
                            gl.uniform_1_f32(f0_u.as_ref(), mt.reflectance);
                            gl.uniform_3_f32_slice(mc_u.as_ref(), &mt.colors);
                            gl.uniform_4_f32_slice(inv_u.as_ref(), &mt.inv);
                            gl.uniform_1_f32(power_u.as_ref(), mt.power);
                            gl.uniform_1_f32(cut_u.as_ref(), mt.alpha_test);
                            gl.uniform_3_f32_slice(top_u.as_ref(), &mt.top);
                            if pass == PASS_BLEND {
                                let additive = mt.blend == forest_core::model3d::Blend::Add;
                                gl.blend_func(glow::SRC_ALPHA, if additive { glow::ONE } else { glow::ONE_MINUS_SRC_ALPHA });
                            }
                            for k in 1..15u32 {
                                gl.active_texture(glow::TEXTURE0 + material_unit(k));
                                gl.bind_texture(glow::TEXTURE_2D, Some(mt.maps[k as usize]));
                            }
                            gl.active_texture(glow::TEXTURE0);
                            gl.bind_texture(glow::TEXTURE_2D, Some(mt.maps[0]));
                        }
                        None => {
                            gl.uniform_1_i32(mode_u.as_ref(), 0);
                            gl.uniform_1_f32(cut_u.as_ref(), 0.0);
                            gl.uniform_4_f32_slice(inv_u.as_ref(), flip);
                            gl.active_texture(glow::TEXTURE0);
                            gl.bind_texture(glow::TEXTURE_2D, *tex);
                        }
                    }
                    gl.uniform_1_i32(textured.as_ref(), tex.is_some() as i32);
                    gl.draw_elements_instanced(glow::TRIANGLES, *n as i32, glow::UNSIGNED_INT, (*start * 4) as i32, 1);
                }
            }
        }
        gl.disable(glow::POLYGON_OFFSET_FILL);
        gl.depth_mask(true);
        gl.disable(glow::DEPTH_TEST);
        gl.enable(glow::BLEND);
        gl.bind_vertex_array(None);
        gl.use_program(None);
    }
}

pub fn preview_callback(r: Arc<std::sync::Mutex<Renderer>>, frame: ModelPreviewFrame) -> eframe::egui::PaintCallback {
    let rect = frame.view.rect;
    eframe::egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
            if let Ok(mut r) = r.lock() {
                unsafe { r.paint_model_preview(painter.gl(), &frame) };
            }
        })),
    }
}

pub fn callback(r: Arc<std::sync::Mutex<Renderer>>, frame: Frame) -> eframe::egui::PaintCallback {
    let rect = frame.view.rect;
    eframe::egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
            if let Ok(mut r) = r.lock() {
                unsafe { r.paint(painter.gl(), &frame) };
            }
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use eframe::egui::{pos2, vec2};

    fn hm() -> Heightmap {
        let mut h = Heightmap::new(2048, 2048, 6.0, 50.0);
        h.set(100, 100, 300.0);
        h
    }

    fn view(y: f32) -> View {
        let cam = Camera { pos: [6000.0, y, 6000.0], yaw: 0.3, pitch: -0.3, fov: 1.2, speed: 1.0 };
        View::perspective(&cam, eframe::egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 900.0)), 30.0)
    }

    #[test]
    fn pyramid_tracks_extremes_and_updates() {
        let mut h = hm();
        let mut l = TerrainLod::build(&h);
        assert_eq!(l.levels.last().unwrap()[0], [50.0, 300.0]);
        h.set(100, 100, 900.0);
        l.update(&h, Rect { x0: 100, y0: 100, x1: 100, y1: 100 });
        assert_eq!(l.levels.last().unwrap()[0], [50.0, 900.0]);
    }

    #[test]
    fn selection_is_bounded_and_finest_near_the_camera() {
        let l = TerrainLod::build(&hm());
        let v = view(100.0);
        let p = l.select(&v, 1.0);
        assert!(p.len() > 8 && p.len() < 1200, "{} patches", p.len());
        assert!(p.iter().any(|q| q[3] == 0.0));
        assert!(p.iter().any(|q| q[3] >= 3.0));
        // Quality only trades detail, patches never overlap on a level.
        let mut seen = std::collections::HashSet::new();
        for q in &p {
            assert!(seen.insert((q[0] as i32, q[1] as i32, q[3] as i32)));
        }
    }

    #[test]
    fn high_camera_uses_coarse_patches() {
        let l = TerrainLod::build(&hm());
        let far = l.select(&view(9000.0), 1.0);
        assert!(far.iter().all(|q| q[3] >= 1.0));
    }
}
