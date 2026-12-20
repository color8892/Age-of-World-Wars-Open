// Batched UI quads: one instance per rounded rectangle, atlas icon or glyph.
// Coverage comes from a rounded-rectangle SDF, so corners, borders and
// gradients need no texture. Output is premultiplied alpha.

struct Globals {
    screen: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct Quad {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) top: vec4<f32>,
    @location(3) bottom: vec4<f32>,
    @location(4) border: vec4<f32>,
    @location(5) params: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) half: vec2<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) top: vec4<f32>,
    @location(4) bottom: vec4<f32>,
    @location(5) border: vec4<f32>,
    @location(6) params: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, q: Quad) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    // Grow by one pixel so the anti-aliased edge is not clipped.
    let pad = 1.0;
    let half = q.rect.zw * 0.5;
    let local = (c - 0.5) * (q.rect.zw + 2.0 * pad);
    let pos = q.rect.xy + half + local;
    var out: VsOut;
    out.clip = vec4<f32>(pos.x / g.screen.x * 2.0 - 1.0, 1.0 - pos.y / g.screen.y * 2.0, 0.0, 1.0);
    out.local = local;
    out.half = half;
    let t = (local + half) / max(q.rect.zw, vec2<f32>(1.0));
    out.uv = q.uv.xy + t * q.uv.zw;
    out.top = q.top;
    out.bottom = q.bottom;
    out.border = q.border;
    out.params = q.params;
    return out;
}

fn round_rect(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let radius = min(in.params.x, min(in.half.x, in.half.y));
    let border_w = in.params.y;
    let mode = u32(in.params.z + 0.5);
    let d = round_rect(in.local, in.half, radius);
    let coverage = clamp(0.5 - d, 0.0, 1.0);
    let t = clamp((in.local.y + in.half.y) / max(2.0 * in.half.y, 1.0), 0.0, 1.0);
    var color = mix(in.top, in.bottom, t);
    // Sample unconditionally: textureSample must stay in uniform control flow.
    let texel = textureSample(atlas, atlas_sampler, clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    if mode == 1u {
        // Single-colour mask (icons, glyphs): atlas alpha tinted by the fill.
        color = vec4<f32>(color.rgb, color.a * texel.a);
    } else if mode == 2u {
        color = texel * color;
    }
    if border_w > 0.0 {
        let inside = clamp(0.5 - (d + border_w), 0.0, 1.0);
        color = mix(in.border, color, inside);
    }
    let a = color.a * coverage;
    return vec4<f32>(color.rgb * a, a);
}
