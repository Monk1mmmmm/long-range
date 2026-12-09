// Textured units and buildings (`models.rs`, `UnitMaterial`): ONE shared texture per model, and everything that
// used to be baked into a private copy of it per owner colour, building variant and wear stage is worked out
// here instead, from a few numbers per material:
//   1. brightness (the mod's textures are dark),
//   2. a building's own paint (walls, roofs, blotchy weathering, rain streaks), `F_PAINT`,
//   3. the owner's colour on the team-colour mask (alpha of the texture, or the roof map when `F_ROOF_ALPHA`),
//   4. damage (soot, rust, scratches, dents), `ints.z` = stage 1 or 2,
//   5. pale glass for the glossy close-up version.
// All of it in the texture's own (sRGB-coded) numbers, as the baking did, and only then turned linear.
// Lighting is Bevy's standard PBR; only the base colour changes.
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct UnitParams {
    // rgb: the owner's colour.
    team: vec4<f32>,
    // rgb: wall paint; w: mean brightness of this model's plaster (the paint keeps each texel's own light and dark).
    wall: vec4<f32>,
    // rgb: roof paint; w: mean brightness of this model's coloured roof tiles.
    roof: vec4<f32>,
    // x: brightness; y: 1 = glass shows as pale mirror (the glossy version).
    look: vec4<f32>,
    // x: seed of the variant; y: flags; z: wear stage (0..2); w: seed of the wear.
    ints: vec4<u32>,
}

const F_PAINT: u32 = 1u;
const F_THEMED: u32 = 2u;
const F_ROOF_ALPHA: u32 = 4u;
const F_MASK: u32 = 8u;

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> params: UnitParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var albedo_sampler: sampler;

fn lattice(x: i32, y: i32, seed: u32) -> f32 {
    var h = (bitcast<u32>(x) * 0x9E3779B1u) ^ (bitcast<u32>(y) * 0x85EBCA6Bu) ^ (seed * 0xC2B2AE35u);
    h = h ^ (h >> 15u);
    h = h * 0x2C1B3C6Du;
    h = h ^ (h >> 12u);
    h = h * 0x297A2D39u;
    h = h ^ (h >> 15u);
    return f32(h & 0xFFFFu) / 65535.0;
}

// Smooth value noise, 0..1.
fn vnoise(p: vec2<f32>, seed: u32) -> f32 {
    let f = floor(p);
    let r = p - f;
    let s = r * r * (3.0 - 2.0 * r);
    let i = vec2<i32>(f);
    let a = lattice(i.x, i.y, seed);
    let b = lattice(i.x + 1, i.y, seed);
    let c = lattice(i.x, i.y + 1, seed);
    let d = lattice(i.x + 1, i.y + 1, seed);
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn satur(c: vec3<f32>) -> f32 {
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    return select(0.0, (mx - mn) / mx, mx > 0.001);
}

fn sstep(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// Damage on one texel at `(u, v)` (0..1): soot and scorching, rust, scratches that show bare metal and dents lit
// from the top left. `fine` fades the detail that is finer than a pixel (the baked copies were mipmapped).
fn wear_texel(c_in: vec3<f32>, u: f32, v: f32, stage: u32, sd: u32, fine: f32) -> vec3<f32> {
    var c = c_in;
    let k = f32(stage);
    let lum = luma(c);
    c = c * (1.0 - 0.07 * k);
    let n = vnoise(vec2<f32>(u, v) * 7.0, sd) * 0.6 + vnoise(vec2<f32>(u, v) * 26.0, sd ^ 1u) * 0.4;
    let soot = sstep(0.62 - 0.13 * k, 0.8 - 0.1 * k, n) * (0.5 + 0.2 * k);
    c = c + (c * 0.2 + vec3<f32>(0.015) - c) * soot;
    let r = sstep(0.66 - 0.08 * k, 0.8 - 0.05 * k, vnoise(vec2<f32>(u, v) * 13.0, sd ^ 2u)) * 0.28 * k;
    let rust = vec3<f32>(0.5, 0.24, 0.1);
    c = c + (rust * (0.45 + lum) - c) * r;
    // Scratches and chipped paint: thin bright lines inside scattered patches.
    let blotch = sstep(0.5, 0.65, vnoise(vec2<f32>(u, v) * 5.0, sd ^ 3u));
    let line = max(sstep(0.78, 0.9, vnoise(vec2<f32>(u * 240.0, v * 9.0), sd ^ 4u)), sstep(0.8, 0.92, vnoise(vec2<f32>(u * 10.0, v * 230.0), sd ^ 5u)));
    let s = line * blotch * (0.3 + 0.15 * k) * fine;
    c = c + (vec3<f32>(0.62) - c) * s;
    // Dents: one possible per grid cell, a bump shaded by its slope.
    let g = vec2<f32>(u, v) * 22.0;
    let cell = vec2<i32>(floor(g));
    let chance = 0.1 * k;
    var shade = 0.0;
    var pit = 0.0;
    for (var oy = -1; oy <= 1; oy = oy + 1) {
        for (var ox = -1; ox <= 1; ox = ox + 1) {
            let ix = cell.x + ox;
            let iy = cell.y + oy;
            if lattice(ix, iy, sd ^ 6u) > chance {
                continue;
            }
            let px = f32(ix) + 0.2 + 0.6 * lattice(ix, iy, sd ^ 7u);
            let py = f32(iy) + 0.2 + 0.6 * lattice(ix, iy, sd ^ 8u);
            let rad = 0.18 + 0.3 * lattice(ix, iy, sd ^ 9u);
            let d = vec2<f32>((g.x - px) / rad, (g.y - py) / rad);
            let d2 = dot(d, d);
            if d2 < 1.0 {
                let f = 1.0 - d2;
                shade = shade + (d.x + d.y) * f * 0.5;
                pit = pit + f * f;
            }
        }
    }
    let lit = 1.0 + clamp(shade, -0.6, 0.6) * 0.55 - min(pit, 1.0) * 0.18;
    return c * lit;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // Derivatives and sampling first, in uniform control flow.
    let t = textureSample(albedo, albedo_sampler, in.uv);
    let size = vec2<f32>(textureDimensions(albedo, 0));
    let texel = in.uv * size;
    // Texels per pixel: detail finer than this is a mipmap's job (it would shimmer).
    let fw = max(length(dpdx(texel)), length(dpdy(texel)));
    let flags = params.ints.y;
    var c = t.rgb * params.look.x;

    if (flags & F_PAINT) != 0u {
        // This variant's paint and weathering.
        let sd = params.ints.x;
        let l = luma(c);
        let sat = satur(c);
        if (flags & F_THEMED) != 0u {
            // Models made for a theme keep their own materials; only a little tint.
            c = c * vec3<f32>(0.94 + 0.12 * lattice(1, 0, sd), 0.94 + 0.12 * lattice(2, 0, sd), 0.94 + 0.12 * lattice(3, 0, sd));
        } else {
            // Roof map (alpha): 0 plaster, 128..255 roof, the upper half = how much of it is coloured tile.
            let roofy = select(0.0, sstep(0.25, 0.4, t.a), (flags & F_ROOF_ALPHA) != 0u);
            let tile = select(0.0, clamp((t.a - 0.5) * 2.0, 0.0, 1.0), (flags & F_ROOF_ALPHA) != 0u);
            let paint_roof = c + (params.roof.rgb * l / params.roof.w - c) * 0.9;
            let paint_wall = c + (params.wall.rgb * l / params.wall.w - c) * 0.85;
            let roof_w = select(sstep(0.12, 0.18, sat), tile, (flags & F_ROOF_ALPHA) != 0u);
            let wall_w = sstep(0.45, 0.55, l) * (1.0 - sstep(0.27, 0.33, sat));
            let on_roof = mix(c, paint_roof, roof_w);
            let on_wall = mix(c, paint_wall, wall_w);
            c = mix(on_wall, on_roof, roofy);
        }
        let blot = vnoise(texel / 22.0, sd);
        let streak = vnoise(vec2<f32>(texel.x / 5.0, texel.y / 70.0), sd ^ 77u);
        let streak_fade = 1.0 - sstep(0.7, 1.8, fw);
        let grain_fade = 1.0 - sstep(0.5, 1.2, fw);
        let grain = mix(0.5, lattice(i32(floor(texel.x)), i32(floor(texel.y)), sd), grain_fade);
        let weathered = (0.84 + 0.26 * blot) * (1.0 - 0.22 * streak * streak * streak_fade) * (0.94 + 0.12 * grain);
        c = min(c * weathered, vec3<f32>(0.97));
    }

    if (flags & F_MASK) != 0u {
        // The owner's colour where the team mask is set.
        let k = min(t.a, 1.0);
        let lum = (c.r + c.g + c.b) / 3.0;
        c = c + (params.team.rgb * (0.45 + lum * 1.3) - c) * k;
    }

    if params.ints.z > 0u {
        // Hurt buildings lose window panes: panes are the blue-tinted texels (not on roofs), broken per window
        // (a grid cell about a window's size), the more the worse the damage. A broken pane is dark with a few
        // glass shards left in the frame.
        let roof_here = (flags & F_ROOF_ALPHA) != 0u && t.a > 0.3;
        let blue = t.b > t.r + 0.065 && t.b >= t.g - 0.01 && (flags & F_MASK) == 0u && !roof_here;
        if blue {
            let wsd = params.ints.w ^ 0x5bd1u;
            let cell = vec2<i32>(floor(texel / 14.0));
            let p = select(0.45, 0.85, params.ints.z > 1u);
            if lattice(cell.x, cell.y, wsd) < p {
                let shard = sstep(0.56, 0.64, vnoise(texel * 0.3, wsd ^ 11u));
                c = mix(vec3<f32>(0.025, 0.022, 0.02), c * 1.25 + vec3<f32>(0.05), shard * 0.8);
            }
        }
        c = wear_texel(c, in.uv.x, in.uv.y, params.ints.z, params.ints.w, 1.0 - sstep(0.35, 0.9, fw));
    }

    // Glass is a tinted mirror: its reflections take the base colour, and dark panes would reflect next to
    // nothing, so they are lightened towards a pale grey-blue (only the glossy version has panes: metallic 1).
    if params.look.y > 0.5 && pbr_input.material.metallic > 0.95 {
        c = c * 0.35 + vec3<f32>(190.0, 204.0, 220.0) / 255.0 * 0.65;
    }

    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let base = pbr_input.material.base_color;
    pbr_input.material.base_color = vec4<f32>(to_linear(c) * base.rgb, base.a);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
