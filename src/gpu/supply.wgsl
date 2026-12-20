// Supply overlay: railway lines (quads of constant screen width laid along
// the ground between supply-node positions, with cross-ties) and supply hub
// icons (screen-aligned sprites from the game's hub art).

const WATER_HEIGHT: f32 = 9.5;
const HEIGHT_SCALE: f32 = 0.1;

struct Glyph {
    rect: vec4<f32>,
    metrics: vec4<f32>,
};

struct SupplyGlobals {
    view_proj: mat4x4<f32>,
    screen: vec2<f32>,
    map_size: vec2<f32>,
    camera_x: f32,
    rail_alpha: f32,
    icon_alpha: f32,
    icon_scale: f32,
    icon_cell: vec2<f32>,
    icon_cols: f32,
    label_alpha: f32,
    // Label background in the atlas (x, y, w, h).
    label_bg: vec4<f32>,
    // Digits 0-9, '.', '/': atlas rect and (x offset, y offset, advance, line height).
    glyphs: array<Glyph, 12>,
};

@group(0) @binding(0) var<uniform> sg: SupplyGlobals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var heightmap: texture_2d<f32>;

fn ground(p: vec2<f32>) -> vec4<f32> {
    let w = i32(sg.map_size.x);
    let x = ((i32(floor(p.x)) % w) + w) % w;
    let z = clamp(i32(floor(p.y)), 0, i32(sg.map_size.y) - 1);
    let h = textureLoad(heightmap, vec2<i32>(x, z), 0).r * 255.0 * HEIGHT_SCALE;
    return vec4<f32>(p.x, max(h, WATER_HEIGHT) + 0.15, p.y, 1.0);
}

fn nearest_copy(x: f32) -> f32 {
    return round((sg.camera_x - x) / sg.map_size.x) * sg.map_size.x;
}

// ---------------------------------------------------------------- railways

struct Rail {
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) level: f32,
    @location(3) connected: f32,
    @location(4) damaged: f32,
    @location(5) conversion: f32,
};

struct RailOut {
    @builtin(position) clip: vec4<f32>,
    // x: -1..1 across the line; y: pixels along it.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) connected: f32,
    @location(2) @interpolate(flat) half_width: f32,
    @location(3) @interpolate(flat) damaged: f32,
    @location(4) @interpolate(flat) conversion: f32,
};

@vertex
fn vs_rail(@builtin(vertex_index) vi: u32, r: Rail) -> RailOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let shift = vec2<f32>(nearest_copy(r.a.x), 0.0);
    let ca = sg.view_proj * ground(r.a + shift);
    let cb = sg.view_proj * ground(r.b + shift);
    let sa = ca.xy / ca.w * 0.5 * sg.screen;
    let sb = cb.xy / cb.w * 0.5 * sg.screen;
    let len = max(length(sb - sa), 0.001);
    let dir = (sb - sa) / len;
    let normal = vec2<f32>(-dir.y, dir.x);
    let half_width = 0.9 + 0.45 * r.level;
    // Extend each end by half a width so consecutive segments join.
    let along = select(-half_width, half_width, c.x > 0.5);
    var clip = select(ca, cb, c.x > 0.5);
    let px = normal * c.y * (half_width + 1.0) + dir * along;
    clip.x += px.x * 2.0 / sg.screen.x * clip.w;
    clip.y += px.y * 2.0 / sg.screen.y * clip.w;
    var out: RailOut;
    out.clip = clip;
    out.local = vec2<f32>(c.y * (half_width + 1.0), c.x * len + along);
    out.connected = r.connected;
    out.half_width = half_width;
    out.damaged = r.damaged;
    out.conversion = r.conversion;
    return out;
}

@fragment
fn fs_rail(in: RailOut) -> @location(0) vec4<f32> {
    let d = abs(in.local.x);
    // Antialiased edge one pixel wide.
    let cover = clamp(in.half_width + 0.5 - d, 0.0, 1.0);
    // Cross-ties every few pixels, slightly lighter than the rails.
    let tie = step(0.55, fract(in.local.y / 4.0));
    let known_rail = select(vec3<f32>(0.10, 0.08, 0.07), vec3<f32>(0.62, 0.12, 0.10), in.connected < 0.5);
    let rail = select(known_rail,vec3<f32>(0.45,0.45,0.45),in.connected<0.0);
    let live_color = mix(rail, rail + vec3<f32>(0.22, 0.2, 0.17), tie * step(d, in.half_width - 0.8));
    let damaged_color = select(live_color, vec3<f32>(0.98, 0.48, 0.08), in.damaged > 0.0);
    let color = select(damaged_color, vec3<f32>(0.36, 0.60, 0.94), in.conversion > 0.0);
    let damaged_dash = select(1.0, step(0.35, fract(in.local.y / 18.0)), in.damaged > 0.0);
    let dash = select(damaged_dash, step(0.5, fract(in.local.y / 8.0)), in.conversion > 0.0);
    let a = cover * sg.rail_alpha * dash;
    return vec4<f32>(color * a, a);
}

// ---------------------------------------------------------------- hub icons

struct Icon {
    @location(0) pos: vec2<f32>,
    @location(1) cell: u32,
    @location(2) supply: u32,
    @location(3) demand: u32,
};

struct IconOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_icon(@builtin(vertex_index) vi: u32, inst: Icon) -> IconOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let p = inst.pos + vec2<f32>(nearest_copy(inst.pos.x), 0.0);
    var clip = sg.view_proj * ground(p);
    let size = sg.icon_cell * sg.icon_scale;
    let px = (c - 0.5) * size;
    clip.x += px.x * 2.0 / sg.screen.x * clip.w;
    clip.y -= px.y * 2.0 / sg.screen.y * clip.w;
    let origin = vec2<f32>(f32(inst.cell % u32(sg.icon_cols)), f32(inst.cell / u32(sg.icon_cols))) * sg.icon_cell;
    var out: IconOut;
    out.clip = clip;
    out.uv = (origin + c * sg.icon_cell) / vec2<f32>(textureDimensions(atlas));
    return out;
}

@fragment
fn fs_icon(in: IconOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(atlas));
    let t = textureLoad(atlas, vec2<i32>(min(in.uv * dims, dims - 1.0)), 0);
    // The atlas is straight alpha.
    let a = t.a * sg.icon_alpha;
    return vec4<f32>(t.rgb * a, a);
}

// ---------------------------------------------------------------- hub labels

struct LabelOut {
    @builtin(position) clip: vec4<f32>,
    // Pixel position inside the label background.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) supply: u32,
    @location(2) @interpolate(flat) demand: u32,
    // Label width in pixels: the background stretched to fit the text.
    @location(3) @interpolate(flat) width: f32,
};

@vertex
fn vs_label(@builtin(vertex_index) vi: u32, inst: Icon) -> LabelOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let p = inst.pos + vec2<f32>(nearest_copy(inst.pos.x), 0.0);
    var clip = sg.view_proj * ground(p);
    var len = 0u;
    let chars = label_text(inst.supply, inst.demand, &len);
    var text_w = 0.0;
    for (var i = 0u; i < len; i++) {
        text_w += sg.glyphs[chars[i]].metrics.z;
    }
    // Below the icon and a little to the right, as in mapicons.gui.
    let size = vec2<f32>(max(sg.label_bg.z, text_w + 12.0), sg.label_bg.w);
    let px = (vec2<f32>(18.0, 40.0) + (c - 0.5) * size) * sg.icon_scale;
    clip.x += px.x * 2.0 / sg.screen.x * clip.w;
    clip.y -= px.y * 2.0 / sg.screen.y * clip.w;
    var out: LabelOut;
    out.clip = clip;
    out.local = c * size;
    out.supply = inst.supply;
    out.demand = inst.demand;
    out.width = size.x;
    return out;
}

fn load_atlas(p: vec2<f32>) -> vec4<f32> {
    return textureLoad(atlas, vec2<i32>(p), 0);
}

// Glyph indices of "S.s/D.d" for tenths values, returned with the count.
fn label_text(supply: u32, demand: u32, out_len: ptr<function, u32>) -> array<u32, 12> {
    var chars: array<u32, 12>;
    var n = 0u;
    if (supply == 0xffffffffu) { *out_len=0u;return chars; }
    for (var part = 0u; part < 2u; part++) {
        if (part == 1u && demand == 0xffffffffu) { break; }
        let v = select(demand, supply, part == 0u);
        let whole = v / 10u;
        // Integer digits, most significant first (at most 3).
        var digits = array<u32, 3>(0u, 0u, 0u);
        var len = 0u;
        var w = whole;
        loop {
            digits[len] = w % 10u;
            w = w / 10u;
            len += 1u;
            if (w == 0u || len == 3u) { break; }
        }
        for (var i = 0u; i < len; i++) {
            chars[n] = digits[len - 1u - i];
            n += 1u;
        }
        chars[n] = 10u;
        chars[n + 1u] = v % 10u;
        n += 2u;
        if (part == 0u && demand != 0xffffffffu) {
            chars[n] = 11u;
            n += 1u;
        }
    }
    *out_len = n;
    return chars;
}

@fragment
fn fs_label(in: LabelOut) -> @location(0) vec4<f32> {
    if (in.supply == 0xffffffffu) { discard; }
    let bg = sg.label_bg;
    let lp = min(in.local, vec2<f32>(in.width, bg.w) - 0.001);
    // Keep 8-pixel ends, stretch the middle of the background.
    var sx = lp.x;
    if (lp.x > in.width - 8.0) {
        sx = bg.z - (in.width - lp.x);
    } else if (lp.x > 8.0) {
        sx = 8.0 + (lp.x - 8.0) / max(in.width - 16.0, 1.0) * (bg.z - 16.0);
    }
    var color = load_atlas(bg.xy + vec2<f32>(min(sx, bg.z - 0.001), lp.y));
    color = vec4<f32>(color.rgb * color.a, color.a);

    var len = 0u;
    let chars = label_text(in.supply, in.demand, &len);
    var width = 0.0;
    for (var i = 0u; i < len; i++) {
        width += sg.glyphs[chars[i]].metrics.z;
    }
    // White when supply covers demand, red otherwise.
    let ink = select(vec3<f32>(1.0, 0.35, 0.3), vec3<f32>(1.0, 0.97, 0.9), in.supply >= in.demand || in.demand == 0xffffffffu);
    var pen = (in.width - width) * 0.5;
    let top = (bg.w - sg.glyphs[0].metrics.w) * 0.5;
    for (var i = 0u; i < len; i++) {
        let g = sg.glyphs[chars[i]];
        let q = lp - vec2<f32>(pen + g.metrics.x, top + g.metrics.y);
        if (q.x >= 0.0 && q.y >= 0.0 && q.x < g.rect.z && q.y < g.rect.w) {
            let t = load_atlas(g.rect.xy + q);
            let a = t.a;
            color = vec4<f32>(ink * a, a) + color * (1.0 - a);
        }
        pen += g.metrics.z;
    }
    return color * sg.label_alpha;
}
