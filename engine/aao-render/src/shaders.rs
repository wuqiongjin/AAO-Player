//! Embedded WGSL shaders for AAO Player's 120Hz `wgpu` renderer.

pub const BAND_WGSL: &str = r#"
struct BandUniforms {
    size: vec2<f32>,
    opacity: f32,
    _pad0: f32,
    color_normal: vec4<f32>,
    color_sp: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> uniforms: BandUniforms;

@group(0) @binding(1)
var lut: texture_2d<f32>;

struct VsIn {
    @location(0) position: vec2<f32>,
    @location(1) profile: vec3<f32>,
    @location(2) material: f32,
    @location(3) segment: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) band: vec3<f32>,
    @location(1) @interpolate(flat) skin: i32,
    @location(2) @interpolate(flat) coverage_segment: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let ndc = (in.position / uniforms.size) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.band = in.profile;
    out.skin = i32(in.material + 0.5);
    out.coverage_segment = in.segment;
    return out;
}

fn integrated_profile(u: f32, skin: i32) -> f32 {
    let idx = min(abs(u), 1.0) * 1024.0;
    let lo = i32(idx);
    let hi = min(lo + 1, 1024);
    let row = skin + 4;
    let a = textureLoad(lut, vec2<i32>(lo, row), 0).r;
    let b = textureLoad(lut, vec2<i32>(hi, row), 0).r;
    return sign(u) * mix(a, b, fract(idx));
}

struct FilteredResult {
    cross_section: f32,
    phase: f32,
};

fn filtered_profile(
    frag_x: f32,
    y: f32,
    band: vec3<f32>,
    skin: i32,
    seg: vec4<f32>,
    half_slope: f32,
    phase_slope: f32,
) -> FilteredResult {
    let y0 = max(y - 0.5, seg.x);
    let y1 = min(y + 0.5, seg.y);
    let offset = (y0 + y1) * 0.5 - y;
    let half_width = max(1e-5, band.y + half_slope * offset);
    let phase = band.z + phase_slope * offset;
    let denom = max(1e-5, seg.y - seg.x);
    let t = (vec2<f32>(y0, y1) - vec2<f32>(seg.x)) / denom;
    let center = mix(vec2<f32>(seg.z), vec2<f32>(seg.w), t);
    let travel = abs(center.y - center.x);

    var cross_section: f32;
    if (travel < 1.0) {
        let u = frag_x - (center.x + center.y) * 0.5;
        cross_section = (y1 - y0) * half_width * (
            integrated_profile((u + 0.5) / half_width, skin)
            - integrated_profile((u - 0.5) / half_width, skin)
        );
    } else {
        let left = min(center.x, center.y);
        let right = max(center.x, center.y);
        let upper = (vec2<f32>(frag_x - 0.25, frag_x + 0.25) - vec2<f32>(left)) / half_width;
        let lower = (vec2<f32>(frag_x - 0.25, frag_x + 0.25) - vec2<f32>(right)) / half_width;
        let summed =
            integrated_profile(upper.x, skin) - integrated_profile(lower.x, skin)
            + integrated_profile(upper.y, skin) - integrated_profile(lower.y, skin);
        cross_section = (y1 - y0) * half_width * summed / (2.0 * travel);
    }
    return FilteredResult(cross_section, phase);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let half_slope = dpdy(in.band.y);
    let phase_slope = dpdy(in.band.z);

    let filtered = in.coverage_segment.y > in.coverage_segment.x;
    var phase = in.band.z;
    var cross_section: f32;
    var coverage = 1.0;

    if (filtered) {
        let res = filtered_profile(
            in.clip_pos.x,
            in.clip_pos.y,
            in.band,
            in.skin,
            in.coverage_segment,
            half_slope,
            phase_slope,
        );
        cross_section = res.cross_section;
        phase = res.phase;
    } else {
        let dist_from_center = abs(in.clip_pos.x - in.band.x);
        coverage = clamp(in.band.y - dist_from_center, 0.0, 1.0);
        let cross_idx = i32(clamp(dist_from_center / max(1e-5, in.band.y), 0.0, 1.0) * 1024.0);
        cross_section = textureLoad(lut, vec2<i32>(cross_idx, in.skin * 2), 0).r;
    }

    let along_idx = i32(clamp(phase, 0.0, 1.0) * 256.0);
    let along = textureLoad(lut, vec2<i32>(along_idx, in.skin * 2 + 1), 0).r;
    let bias = select(0.0, 0.5, filtered);
    let alpha = floor(clamp(cross_section * along * coverage * uniforms.opacity, 0.0, 1.0) * 255.0 + bias) / 255.0;
    if (alpha <= 0.0) {
        discard;
    }

    let rgb = select(uniforms.color_normal.rgb, uniforms.color_sp.rgb, in.skin != 0);
    return vec4<f32>(rgb, alpha);
}
"#;

pub const SPRITE_WGSL: &str = r#"
struct ScreenUniforms {
    size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> screen: ScreenUniforms;

@group(1) @binding(0)
var sprite_tex: texture_2d<f32>;

@group(1) @binding(1)
var sprite_sampler: sampler;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) mode: u32,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) mode: u32,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let ndc = (in.pos / screen.size) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.mode = in.mode;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let tex = textureSample(sprite_tex, sprite_sampler, in.uv);
    if (in.mode == 1u) {
        let a = tex.a * in.color.a;
        if (a <= 0.001) {
            discard;
        }
        return vec4<f32>(in.color.rgb, a);
    }
    let out = tex * in.color;
    if (out.a <= 0.001) {
        discard;
    }
    return out;
}
"#;
