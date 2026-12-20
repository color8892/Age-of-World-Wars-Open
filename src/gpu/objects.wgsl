// 3D map objects (forests, city buildings): the game's meshes, instanced,
// standing on the heightmap, lit by the same sun as the map (with night).

const WATER_HEIGHT: f32 = 9.5;
const HEIGHT_SCALE: f32 = 0.1;

struct ObjectGlobals {
    view_proj: mat4x4<f32>,
    map_size: vec2<f32>,
    camera_x: f32,
    // Fades objects in as the camera comes close (0..1).
    alpha: f32,
    // Subsolar longitude, declination (degrees), unused, unused.
    sun: vec4<f32>,
    quality: vec4<f32>,
};

@group(0) @binding(0) var<uniform> og: ObjectGlobals;
@group(0) @binding(1) var heightmap: texture_2d<f32>;
@group(0) @binding(2) var tex_sampler: sampler;
@group(1) @binding(0) var diffuse: texture_2d<f32>;

struct Vertex {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct Instance {
    @location(3) at: vec2<f32>,
    @location(4) rot: f32,
    @location(5) scale: f32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) map_xz: vec2<f32>,
    @location(3) world: vec3<f32>,
};

fn ground(p: vec2<f32>) -> f32 {
    let w = i32(og.map_size.x);
    let x = ((i32(floor(p.x)) % w) + w) % w;
    let z = clamp(i32(floor(p.y)), 0, i32(og.map_size.y) - 1);
    return max(textureLoad(heightmap, vec2<i32>(x, z), 0).r * 255.0 * HEIGHT_SCALE, WATER_HEIGHT);
}

@vertex
fn vs_main(v: Vertex, inst: Instance) -> VsOut {
    // The models' z axis points north; the map's z runs south.
    let local = vec3<f32>(v.pos.x, v.pos.y, -v.pos.z) * inst.scale;
    let n = vec3<f32>(v.normal.x, v.normal.y, -v.normal.z);
    let c = cos(inst.rot);
    let s = sin(inst.rot);
    let rotated = vec3<f32>(c * local.x - s * local.z, local.y, s * local.x + c * local.z);
    var at = inst.at;
    at.x += round((og.camera_x - at.x) / og.map_size.x) * og.map_size.x;
    let world = vec3<f32>(at.x + rotated.x, ground(inst.at) + rotated.y, at.y + rotated.z);
    var out: VsOut;
    out.clip = og.view_proj * vec4<f32>(world, 1.0);
    // Paradox meshes store v flipped.
    out.uv = vec2<f32>(v.uv.x, -v.uv.y);
    out.normal = vec3<f32>(c * n.x - s * n.z, n.y, s * n.x + c * n.z);
    out.map_xz = inst.at;
    out.world=world;
    return out;
}

fn longitude(x: f32) -> f32 {
    return (x - 2794.0) / 15.64;
}

fn latitude(y: f32) -> f32 {
    let z = og.map_size.y - y;
    let zs = array<f32, 8>(0.0, 120.0, 650.0, 1150.0, 1565.0, 1733.0, 1958.0, 2048.0);
    let ls = array<f32, 8>(-45.0, -34.0, 0.0, 30.0, 52.0, 60.0, 69.0, 73.0);
    var lat = ls[7];
    for (var i = 0; i < 7; i++) {
        if (z <= zs[i + 1]) {
            lat = mix(ls[i], ls[i + 1], clamp((z - zs[i]) / (zs[i + 1] - zs[i]), 0.0, 1.0));
            break;
        }
    }
    return lat;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = textureSample(diffuse, tex_sampler, in.uv);
    // Leaves and fences are cut out by alpha; fade-in is dithered.
    let dither = fract(dot(floor(in.clip.xy), vec2<f32>(0.0671, 0.5831)) * 7.13);
    if (t.a < 0.5 || dither > og.alpha) {
        discard;
    }
    let light = normalize(vec3<f32>(-0.45, 0.75, -0.5));
    let shade = 0.55 + 0.6 * max(dot(normalize(in.normal), light), 0.0);
    var occlusion=1.0;
    if(og.quality.y>0.5){occlusion=heightfield_shadow(heightmap,og.map_size,in.world,light);}
    var color = t.rgb * shade * occlusion;
    // Night, as on the map.
    let rad = 0.017453292;
    let lat = latitude(in.map_xz.y) * rad;
    let dec = og.sun.y * rad;
    let cz = sin(lat) * sin(dec) + cos(lat) * cos(dec) * cos((longitude(in.map_xz.x) - og.sun.x) * rad);
    let day = smoothstep(-0.14, 0.1, cz);
    color = mix(color * vec3<f32>(0.3, 0.36, 0.52), color, day);
    color = pow(max(color, vec3<f32>(0.0)), vec3<f32>(og.sun.w));
    return vec4<f32>(color, 1.0);
}
