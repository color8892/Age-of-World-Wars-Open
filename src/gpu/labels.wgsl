// Country names: glyph quads lying on the map surface, textured from the
// packed map-font atlas, fading with zoom like the game's map names.

const WATER_HEIGHT: f32 = 9.5;
const HEIGHT_SCALE: f32 = 0.1;

struct LabelGlobals {
    view_proj: mat4x4<f32>,
    screen: vec2<f32>,
    map_size: vec2<f32>,
    camera_x: f32,
    fade: f32,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> lg: LabelGlobals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var heightmap: texture_2d<f32>;

struct Inst {
    @location(0) center: vec2<f32>,
    @location(1) axis_x: vec2<f32>,
    @location(2) axis_y: vec2<f32>,
    @location(3) uv: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
};

fn ground(p: vec2<f32>) -> vec4<f32> {
    let w = i32(lg.map_size.x);
    let x = ((i32(floor(p.x)) % w) + w) % w;
    let z = clamp(i32(floor(p.y)), 0, i32(lg.map_size.y) - 1);
    let h = textureLoad(heightmap, vec2<i32>(x, z), 0).r * 255.0 * HEIGHT_SCALE;
    return vec4<f32>(p.x, max(h, WATER_HEIGHT) + 0.2, p.y, 1.0);
}

fn to_screen(clip: vec4<f32>) -> vec2<f32> {
    return clip.xy / clip.w * 0.5 * lg.screen;
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Inst) -> VsOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, -1.0),
    );
    let c = corners[vi];
    // Use the copy of the glyph nearest the camera (the map wraps).
    var center = inst.center;
    center.x += round((lg.camera_x - center.x) / lg.map_size.x) * lg.map_size.x;
    let p = center + inst.axis_x * c.x + inst.axis_y * c.y;
    var out: VsOut;
    out.clip = lg.view_proj * ground(p);
    out.uv = vec2<f32>(mix(inst.uv.x, inst.uv.z, c.x * 0.5 + 0.5), mix(inst.uv.w, inst.uv.y, c.y * 0.5 + 0.5));
    // Glyph height on screen: too small to read, or so large the name no
    // longer fits the view, fades out.
    let top = to_screen(lg.view_proj * vec4<f32>(center.x + inst.axis_y.x, WATER_HEIGHT, center.y + inst.axis_y.y, 1.0));
    let bottom = to_screen(lg.view_proj * vec4<f32>(center.x - inst.axis_y.x, WATER_HEIGHT, center.y - inst.axis_y.y, 1.0));
    let px = length(top - bottom);
    out.alpha = lg.fade * smoothstep(5.0, 10.0, px) * (1.0 - smoothstep(170.0, 300.0, px));
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let a = textureSample(atlas, atlas_sampler, in.uv).a * in.alpha * 0.72;
    // Dark ink, premultiplied.
    return vec4<f32>(vec3<f32>(0.04, 0.04, 0.05) * a, a);
}
