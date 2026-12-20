// On-map unit counters: one screen-aligned quad per instance, anchored at a
// world position, textured from the counter atlas (premultiplied alpha), with
// the division count drawn from digit glyphs and organisation/strength bars.

struct Digit {
    rect: vec4<f32>,     // atlas x, y, w, h
    metrics: vec4<f32>,  // x offset, y offset, advance, -
};

struct CounterGlobals {
    view_proj: mat4x4<f32>,
    screen: vec2<f32>,
    cell: vec2<f32>,
    cols: u32,
    scale: f32,
    _pad: vec2<f32>,
    digits: array<Digit, 11>,
};

@group(0) @binding(0) var<uniform> cg: CounterGlobals;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct Inst {
    @location(0) pos: vec3<f32>,
    @location(1) cell: u32,
    @location(2) count: u32,
    @location(3) strength: f32,
    @location(4) org: f32,
    @location(5) selected: u32,
    @location(6) symbol_cell: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) cell: u32,
    @location(2) @interpolate(flat) count: u32,
    @location(3) @interpolate(flat) bars: vec2<f32>,
    @location(4) @interpolate(flat) selected: u32,
    @location(5) @interpolate(flat) symbol_cell: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Inst) -> VsOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    var clip = cg.view_proj * vec4<f32>(inst.pos, 1.0);
    // Offset in pixels from the anchor: centred horizontally, sitting above it.
    let size = cg.cell * cg.scale;
    let px = vec2<f32>((c.x - 0.5) * size.x, (c.y - 1.0) * size.y);
    clip.x += px.x * 2.0 / cg.screen.x * clip.w;
    clip.y -= px.y * 2.0 / cg.screen.y * clip.w;
    var out: VsOut;
    out.clip = clip;
    out.local = c * cg.cell;
    out.cell = inst.cell;
    out.count = inst.count;
    out.bars = vec2<f32>(inst.org, inst.strength);
    out.selected = inst.selected;
    out.symbol_cell = inst.symbol_cell;
    return out;
}

fn over(dst: vec4<f32>, src: vec4<f32>) -> vec4<f32> {
    return src + dst * (1.0 - src.a);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let lp = min(in.local, cg.cell - 0.001);
    let origin = vec2<f32>(f32(in.cell % cg.cols), f32(in.cell / cg.cols)) * cg.cell;
    var color = textureLoad(atlas, vec2<i32>(origin + lp), 0);

    // Shared transparent symbol cells add branch detail without duplicating
    // each country's flag/skin. Unknown/mixed stacks use a generic frame.
    if (in.symbol_cell != 4294967295u) {
        let symbol_origin=vec2<f32>(f32(in.symbol_cell % cg.cols),f32(in.symbol_cell / cg.cols))*cg.cell;
        color=over(color,textureLoad(atlas,vec2<i32>(symbol_origin+lp),0));
    }
    // Division count, centred in the dark window of the counter (x 34..58).
    var digits = array<u32, 3>(0u, 0u, 0u);
    var n = min(in.count, 999u);
    var len = 0u;
    loop {
        digits[len] = n % 10u;
        n = n / 10u;
        len += 1u;
        if (n == 0u || len == 3u) { break; }
    }
    if (in.count == 4294967295u) { digits[0] = 10u; len = 1u; }
    var width = 0.0;
    for (var i = 0u; i < len; i++) {
        width += cg.digits[digits[i]].metrics.z;
    }
    var pen = 46.0 - width * 0.5;
    for (var i = 0u; i < len; i++) {
        let g = cg.digits[digits[len - 1u - i]];
        let gp = vec2<f32>(pen + g.metrics.x, 4.0 + g.metrics.y);
        let q = lp - gp;
        if (q.x >= 0.0 && q.y >= 0.0 && q.x < g.rect.z && q.y < g.rect.w) {
            let t = textureLoad(atlas, vec2<i32>(g.rect.xy + q), 0);
            color = over(color, vec4<f32>(t.a * vec3<f32>(1.0, 0.95, 0.8), t.a));
        }
        pen += g.metrics.z;
    }

    // Organisation (green) and strength (grey) bars under the number window.
    if (lp.x >= 34.0 && lp.x < 58.0) {
        let fill = (lp.x - 34.0) / 24.0;
        if (lp.y >= 20.0 && lp.y < 21.5 && in.bars.x >= 0.0) {
            let on = fill < in.bars.x;
            color = select(vec4<f32>(0.1, 0.1, 0.1, 1.0), vec4<f32>(0.35, 0.8, 0.3, 1.0), on);
        } else if (lp.y >= 22.0 && lp.y < 23.5 && in.bars.y >= 0.0) {
            let on = fill < in.bars.y;
            color = select(vec4<f32>(0.1, 0.1, 0.1, 1.0), vec4<f32>(0.85, 0.85, 0.8, 1.0), on);
        }
    }

    if (in.selected != 0u) {
        let edge = lp.x < 1.5 || lp.y < 1.5 || lp.x > cg.cell.x - 1.5 || lp.y > cg.cell.y - 1.5;
        if (edge) {
            color = vec4<f32>(1.0, 0.85, 0.3, 1.0);
        }
    }
    return color;
}
