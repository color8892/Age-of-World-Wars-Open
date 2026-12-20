// Battles: attack arrows lying on the map from the attacking province into the
// attacked one (animated stripes), and the game's land-combat map icon with a
// direction indicator turned toward the attacker and the attack progress.

const WATER_HEIGHT: f32 = 9.5;
const HEIGHT_SCALE: f32 = 0.1;

struct Glyph {
    rect: vec4<f32>,
    metrics: vec4<f32>,
};

struct BattleGlobals {
    view_proj: mat4x4<f32>,
    screen: vec2<f32>,
    map_size: vec2<f32>,
    camera_x: f32,
    time: f32,
    arrow_alpha: f32,
    icon_alpha: f32,
    // Atlas rectangles (x, y, w, h): the combat icon and the direction indicator.
    icon: vec4<f32>,
    indicator: vec4<f32>,
    // Digits 0-9 then '%': atlas rect and (x offset, y offset, advance, line height).
    glyphs: array<Glyph, 11>,
};

@group(0) @binding(0) var<uniform> bg: BattleGlobals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var heightmap: texture_2d<f32>;

struct Battle {
    @location(0) pos: vec2<f32>,
    @location(1) from_pos: vec2<f32>,
    @location(2) progress: u32,
    // 0: others' battle, 1: the player attacks, 2: the player defends.
    @location(3) side: u32,
};

fn ground(p: vec2<f32>) -> vec4<f32> {
    let w = i32(bg.map_size.x);
    let x = ((i32(floor(p.x)) % w) + w) % w;
    let z = clamp(i32(floor(p.y)), 0, i32(bg.map_size.y) - 1);
    let h = textureLoad(heightmap, vec2<i32>(x, z), 0).r * 255.0 * HEIGHT_SCALE;
    return vec4<f32>(p.x, max(h, WATER_HEIGHT) + 0.3, p.y, 1.0);
}

fn nearest_copy(x: f32) -> f32 {
    return round((bg.camera_x - x) / bg.map_size.x) * bg.map_size.x;
}

fn side_color(side: u32) -> vec3<f32> {
    if (side == 1u) { return vec3<f32>(0.35, 0.78, 0.25); }
    if (side == 2u) { return vec3<f32>(0.88, 0.16, 0.1); }
    // 3: the player's move orders.
    if (side == 3u) { return vec3<f32>(0.6, 0.92, 0.5); }
    return vec3<f32>(0.92, 0.55, 0.15);
}

fn to_screen(clip: vec4<f32>) -> vec2<f32> {
    return clip.xy / clip.w * 0.5 * bg.screen;
}

// ---------------------------------------------------------------- arrows

struct ArrowOut {
    @builtin(position) clip: vec4<f32>,
    // x: 0..1 along the arrow, y: -1..1 across.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) side: u32,
    @location(2) @interpolate(flat) length: f32,
};

@vertex
fn vs_arrow(@builtin(vertex_index) vi: u32, b: Battle) -> ArrowOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let shift = vec2<f32>(nearest_copy(b.pos.x), 0.0);
    let a = b.from_pos + shift;
    let t = b.pos + shift;
    let d = t - a;
    let len = max(length(d), 0.001);
    let dir = d / len;
    let normal = vec2<f32>(-dir.y, dir.x);
    // From the attacking province's unit position to just short of the
    // target's, wide enough to read at the zoom levels battles show at.
    let start = a + d * 0.05;
    let end = a + d * 0.9;
    // Move orders can span a country: keep them slimmer than battle arrows.
    let half_w = clamp(len * 0.3, 5.0, select(20.0, 10.0, b.side == 3u));
    let p = mix(start, end, c.x) + normal * c.y * half_w;
    var out: ArrowOut;
    out.clip = bg.view_proj * ground(p);
    out.local = c;
    out.side = b.side;
    out.length = len * 0.65 / (2.0 * half_w);
    return out;
}

@fragment
fn fs_arrow(in: ArrowOut) -> @location(0) vec4<f32> {
    let u = in.local.x;
    let v = abs(in.local.y);
    // Shaft for the first 65%, then a head tapering to a point.
    let head_start = 0.65;
    let inside_shaft = u < head_start && v < 0.42;
    let head_half = (1.0 - u) / (1.0 - head_start);
    let inside_head = u >= head_start && v < head_half;
    if (!(inside_shaft || inside_head)) {
        discard;
    }
    // Edge darkening and stripes moving toward the target.
    let edge = select(v / 0.42, v / max(head_half, 0.001), inside_head);
    let stripes = fract(u * in.length * 0.8 - bg.time * 1.2);
    var color = side_color(in.side) * (0.8 + 0.25 * step(0.5, stripes));
    color = mix(color, color * 0.35, smoothstep(0.75, 1.0, edge));
    let a = bg.arrow_alpha * 0.85;
    return vec4<f32>(color * a, a);
}

// ---------------------------------------------------------------- combat icons

struct IconOut {
    @builtin(position) clip: vec4<f32>,
    // Pixel position inside the quad.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) progress: u32,
    @location(2) @interpolate(flat) side: u32,
    // Screen direction toward the attacker (y down).
    @location(3) @interpolate(flat) dir: vec2<f32>,
};

fn icon_vertex(vi: u32, b: Battle, size: vec2<f32>) -> IconOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let shift = vec2<f32>(nearest_copy(b.pos.x), 0.0);
    var clip = bg.view_proj * ground(b.pos + shift);
    let from_clip = bg.view_proj * ground(b.from_pos + shift);
    var d = to_screen(from_clip) - to_screen(clip);
    d = vec2<f32>(d.x, -d.y);
    let px = (c - 0.5) * size;
    clip.x += px.x * 2.0 / bg.screen.x * clip.w;
    clip.y -= px.y * 2.0 / bg.screen.y * clip.w;
    var out: IconOut;
    out.clip = clip;
    out.local = c * size;
    out.progress = b.progress;
    out.side = b.side;
    out.dir = d / max(length(d), 0.001);
    return out;
}

@vertex
fn vs_indicator(@builtin(vertex_index) vi: u32, b: Battle) -> IconOut {
    return icon_vertex(vi, b, bg.indicator.zw);
}

@fragment
fn fs_indicator(in: IconOut) -> @location(0) vec4<f32> {
    // The teardrop points up in the texture: rotate it toward the attacker.
    let size = bg.indicator.zw;
    let q = in.local - size * 0.5;
    let up = vec2<f32>(0.0, -1.0);
    let cs = dot(in.dir, up);
    let sn = in.dir.x * up.y - in.dir.y * up.x;
    let r = vec2<f32>(cs * q.x - sn * q.y, sn * q.x + cs * q.y) + size * 0.5;
    if (r.x < 0.0 || r.y < 0.0 || r.x >= size.x || r.y >= size.y) {
        discard;
    }
    let t = textureLoad(atlas, vec2<i32>(bg.indicator.xy + r), 0);
    let a = t.a * bg.icon_alpha;
    let tint = mix(vec3<f32>(1.0), side_color(in.side), 0.55);
    return vec4<f32>(t.rgb * tint * a, a);
}

@vertex
fn vs_icon(@builtin(vertex_index) vi: u32, b: Battle) -> IconOut {
    return icon_vertex(vi, b, bg.icon.zw);
}

@fragment
fn fs_icon(in: IconOut) -> @location(0) vec4<f32> {
    let size = bg.icon.zw;
    let lp = min(in.local, size - 0.001);
    var color = textureLoad(atlas, vec2<i32>(bg.icon.xy + lp), 0);
    color = vec4<f32>(color.rgb * color.a, color.a);

    // Progress as "NN%" in the dark box (x 5..35, y 18..41 of the icon).
    var chars = array<u32, 4>(0u, 0u, 0u, 10u);
    var n = 0u;
    let v = min(in.progress, 100u);
    if (v >= 100u) { chars[0] = 1u; chars[1] = 0u; chars[2] = 0u; chars[3] = 10u; n = 4u; }
    else if (v >= 10u) { chars[0] = v / 10u; chars[1] = v % 10u; chars[2] = 10u; n = 3u; }
    else { chars[0] = v; chars[1] = 10u; n = 2u; }
    var width = 0.0;
    for (var i = 0u; i < n; i++) {
        width += bg.glyphs[chars[i]].metrics.z;
    }
    var pen = 5.0 + (30.0 - width) * 0.5;
    let top = 18.0 + (23.0 - bg.glyphs[0].metrics.w) * 0.5;
    let ink = select(vec3<f32>(1.0, 0.95, 0.85), side_color(in.side) * 1.3, in.side != 0u);
    for (var i = 0u; i < n; i++) {
        let g = bg.glyphs[chars[i]];
        let q = lp - vec2<f32>(pen + g.metrics.x, top + g.metrics.y);
        if (q.x >= 0.0 && q.y >= 0.0 && q.x < g.rect.z && q.y < g.rect.w) {
            let a = textureLoad(atlas, vec2<i32>(g.rect.xy + q), 0).a;
            color = vec4<f32>(ink * a, a) + color * (1.0 - a);
        }
        pen += g.metrics.z;
    }
    return color * bg.icon_alpha;
}
