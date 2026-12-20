// Map renderer: heightmap terrain mesh generated from vertex/instance ids,
// shaded with the game's colormap, terrain detail atlas and its normal maps,
// world normal map, animated water, rivers, and a per-province overlay with
// screen-space country, state and province borders.
//
// All shading is done in gamma space on a non-sRGB target, like the colour
// textures were authored.

const WATER_HEIGHT: f32 = 9.5;       // world units, as in the game's shaders
const HEIGHT_SCALE: f32 = 0.1;       // heightmap byte -> world units
const TILE_PX: f32 = 16.0;           // map pixels per repetition of a terrain tile
const ATLAS_CELLS: f32 = 4.0;        // atlas is a 4x4 grid of tiles
const PAD: f32 = 0.004;              // keep samples away from neighbouring cells
const NONE: u32 = 65535u;

struct Globals {
    view_proj: mat4x4<f32>,
    map_size: vec2<f32>,
    grid_step: f32,
    cols: u32,
    rows: u32,
    selected: u32,
    hovered: u32,
    overlay: f32,
    time: f32,
    stripe_period: f32,
    _pad1: f32,
    _pad2: f32,
    eye: vec4<f32>,
    // Subsolar longitude (degrees), solar declination (degrees), winter
    // strength in the northern and southern hemispheres (0..1).
    sun: vec4<f32>,
    // Cloud opacity, fog of war on (1/0), unused, unused.
    misc: vec4<f32>,
    quality: vec4<f32>, // HQ normals, heightfield shadows, environment reflection, cities
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var heightmap: texture_2d<f32>;
@group(0) @binding(2) var provinces: texture_2d<u32>;
@group(0) @binding(3) var terrain_idx: texture_2d<u32>;
@group(0) @binding(4) var rivers: texture_2d<u32>;
@group(0) @binding(5) var colormap: texture_2d<f32>;
@group(0) @binding(6) var watermap: texture_2d<f32>;
@group(0) @binding(7) var atlas: texture_2d<f32>;
@group(0) @binding(8) var normals: texture_2d<f32>;
@group(0) @binding(9) var repeat_sampler: sampler;
@group(0) @binding(10) var clamp_sampler: sampler;
@group(0) @binding(11) var<storage, read> province_color: array<u32>;
// Low 16 bits: controller; high 16 bits: state index (65535 = none).
@group(0) @binding(12) var<storage, read> controller: array<u32>;
@group(0) @binding(13) var<storage, read> tile_of_terrain: array<u32>;
@group(0) @binding(14) var<storage, read> stripe_color: array<u32>;
@group(0) @binding(15) var atlas_normal: texture_2d<f32>;
@group(0) @binding(16) var water_normal: texture_2d<f32>;
@group(0) @binding(17) var fow_noise: texture_2d<f32>;
// Tiled city-light detail (rgb) and snow noise mask (a).
@group(0) @binding(18) var citylights: texture_2d<f32>;
// Per province: bit 0 visible to the player, bit 1 on a front line, bit 2 held
// by the player's front-line divisions.
@group(0) @binding(19) var<storage, read> flags: array<u32>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    // Map pixel coordinates (not wrapped), for texture lookups.
    @location(0) map_xz: vec2<f32>,
    @location(1) height: f32,
    // World-space x of this copy of the map (for view-dependent shading).
    @location(2) world_x: f32,
};

fn texel(p: vec2<f32>) -> vec2<i32> {
    let w = i32(g.map_size.x);
    let h = i32(g.map_size.y);
    let x = ((i32(floor(p.x)) % w) + w) % w;
    let y = clamp(i32(floor(p.y)), 0, h - 1);
    return vec2<i32>(x, y);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    // One triangle strip per grid row; instances cover rows x map copies (for wrapping).
    let copy = i32(ii / g.rows) - 1;
    let row = ii % g.rows;
    let col = vi / 2u;
    let r = row + (vi % 2u);
    let x = min(f32(col) * g.grid_step, g.map_size.x);
    let z = min(f32(r) * g.grid_step, g.map_size.y - 1.0);
    let h = textureLoad(heightmap, texel(vec2<f32>(x, z)), 0).r * 255.0 * HEIGHT_SCALE;
    let world = vec3<f32>(x + f32(copy) * g.map_size.x, max(h, WATER_HEIGHT), z);
    var out: VsOut;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    out.map_xz = vec2<f32>(x, z);
    out.height = h;
    out.world_x = world.x;
    return out;
}

fn cell_uv(tile: u32, t: vec2<f32>) -> vec2<f32> {
    let cell = vec2<f32>(f32(tile % 4u), f32(tile / 4u)) / ATLAS_CELLS;
    let span = 1.0 / ATLAS_CELLS - 2.0 * PAD;
    return cell + PAD + fract(t) * span;
}

fn tile_color(tile: u32, t: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec3<f32> {
    let span = 1.0 / ATLAS_CELLS - 2.0 * PAD;
    return textureSampleGrad(atlas, repeat_sampler, cell_uv(tile, t), dx * span, dy * span).rgb;
}

fn tile_normal(tile: u32, t: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec3<f32> {
    let span = 1.0 / ATLAS_CELLS - 2.0 * PAD;
    return textureSampleGrad(atlas_normal, repeat_sampler, cell_uv(tile, t), dx * span, dy * span).rgb * 2.0 - 1.0;
}

fn terrain_tile(p: vec2<i32>) -> u32 {
    let idx = textureLoad(terrain_idx, p, 0).r;
    return min(tile_of_terrain[idx], 15u);
}

fn prov(p: vec2<f32>) -> u32 {
    return textureLoad(provinces, texel(p), 0).r;
}

const SUN: vec3<f32> = vec3<f32>(-0.45, 0.75, -0.5);

// Longitude and latitude of a map pixel. The game's map is close to linear in
// longitude (London at x = 2792, 15.64 px per degree); latitude is piecewise
// linear through reference cities (Cape Town, Singapore, Cairo, Berlin, Oslo,
// Murmansk), as the map stretches the north.
fn longitude(x: f32) -> f32 {
    return (x - 2794.0) / 15.64;
}

fn latitude(y: f32) -> f32 {
    let z = g.map_size.y - y;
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

// 1 in daylight, 0 at night, with a soft twilight band.
fn daylight(p: vec2<f32>) -> f32 {
    let rad = 0.017453292;
    let lat = latitude(p.y) * rad;
    let dec = g.sun.y * rad;
    let hour_angle = (longitude(p.x) - g.sun.x) * rad;
    let cos_zenith = sin(lat) * sin(dec) + cos(lat) * cos(dec) * cos(hour_angle);
    return smoothstep(-0.14, 0.1, cos_zenith);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.map_xz;
    let uv = p / g.map_size;
    // Per-pixel filtered height for the shoreline; the mesh only has a vertex every few pixels.
    let height = textureSampleLevel(heightmap, clamp_sampler, uv, 0.0).r * 255.0 * HEIGHT_SCALE;
    let light = normalize(SUN);
    let world_pos = vec3<f32>(in.world_x, max(height, WATER_HEIGHT), p.y);
    let view = normalize(g.eye.xyz - world_pos);

    // Terrain detail: bilinear blend of the four surrounding terrain types.
    let t = p / TILE_PX;
    let dtx = dpdx(t);
    let dty = dpdy(t);
    let base = p - 0.5;
    let f = fract(base);
    let i0 = vec2<i32>(floor(base));
    let w = i32(g.map_size.x);
    let h = i32(g.map_size.y);
    let x0 = ((i0.x % w) + w) % w;
    let x1 = (x0 + 1) % w;
    let y0 = clamp(i0.y, 0, h - 1);
    let y1 = clamp(i0.y + 1, 0, h - 1);
    let t00 = terrain_tile(vec2<i32>(x0, y0));
    let t10 = terrain_tile(vec2<i32>(x1, y0));
    let t01 = terrain_tile(vec2<i32>(x0, y1));
    let t11 = terrain_tile(vec2<i32>(x1, y1));
    let w00 = (1.0 - f.x) * (1.0 - f.y);
    let w10 = f.x * (1.0 - f.y);
    let w01 = (1.0 - f.x) * f.y;
    let w11 = f.x * f.y;
    var detail:vec3<f32>;
    var dn=vec3<f32>(0.0);
    if(g.quality.x>0.5){
        detail = tile_color(t00, t, dtx, dty) * w00 + tile_color(t10, t, dtx, dty) * w10
        + tile_color(t01, t, dtx, dty) * w01 + tile_color(t11, t, dtx, dty) * w11;
        dn = tile_normal(t00, t, dtx, dty) * w00 + tile_normal(t10, t, dtx, dty) * w10
        + tile_normal(t01, t, dtx, dty) * w01 + tile_normal(t11, t, dtx, dty) * w11;
    }else{detail=tile_color(t00,t,dtx,dty);}

    // Large-scale colour from the colormap, modulated by the detail texture.
    let cm4 = textureSample(colormap, clamp_sampler, uv);
    let cm = cm4.rgb;
    var land = clamp(cm * detail * 2.2, vec3<f32>(0.0), vec3<f32>(1.0));

    // Relief lighting: the world normal map (blue channel points up) plus the
    // atlas detail normals, which only matter up close.
    let px = max(length(vec2<f32>(dpdx(p.x), dpdy(p.x))), 0.0001);
    let nm = textureSample(normals, clamp_sampler, uv).rgb * 2.0 - 1.0;
    let detail_strength = clamp(1.5 - px, 0.0, 1.0) * 0.9;
    let n = normalize(vec3<f32>(nm.r, nm.b, -nm.g) + vec3<f32>(dn.x, 0.0, -dn.y) * detail_strength);
    let shade = 0.6 + 0.55 * max(dot(n, light), 0.0);
    var occlusion=1.0;
    if(g.quality.y>0.5){occlusion=heightfield_shadow(heightmap,g.map_size,vec3<f32>(p.x,max(height,WATER_HEIGHT),p.y),light);}
    land *= shade*occlusion;

    // Seasonal snow: the snow line moves south in the northern winter (and
    // north in the southern one), mountains hold snow longer, and the game's
    // snow mask breaks up the edge.
    let lights = textureSample(citylights, repeat_sampler, p / 48.0);
    let lat_deg = latitude(p.y);
    let winter = select(g.sun.w, g.sun.z, lat_deg >= 0.0);
    let snow_line = 72.0 - 24.0 * winter;
    // Continental interiors east of central Europe are colder (Russia,
    // Siberia); the Atlantic coast west of it is milder (Britain, Ireland).
    let lon_deg = longitude(p.x);
    let climate = clamp((lon_deg - 15.0) * 0.12, 0.0, 12.0) + clamp((lon_deg - 10.0) * 0.5, -8.0, 0.0);
    let continental = select(0.0, climate, lat_deg > 30.0 && lon_deg > -30.0 && lon_deg < 150.0);
    let snow_n = textureSample(fow_noise, repeat_sampler, p / 150.0).r;
    let cold = abs(lat_deg) + max(height - 11.0, 0.0) * 2.6 + continental + (snow_n - 0.5) * 9.0 + (lights.a - 0.5) * 3.0;
    let snow = smoothstep(snow_line, snow_line + 4.0, cold);
    land = mix(land, vec3<f32>(0.9, 0.93, 0.97) * shade, snow * 0.85);

    // Rivers (palette indices 0..11; 254 = land, 255 = sea). Bilinear coverage
    // over the 2x2 neighbourhood rounds off the one-pixel staircase.
    let r00 = select(0.0, 1.0, textureLoad(rivers, vec2<i32>(x0, y0), 0).r <= 11u);
    let r10 = select(0.0, 1.0, textureLoad(rivers, vec2<i32>(x1, y0), 0).r <= 11u);
    let r01 = select(0.0, 1.0, textureLoad(rivers, vec2<i32>(x0, y1), 0).r <= 11u);
    let r11 = select(0.0, 1.0, textureLoad(rivers, vec2<i32>(x1, y1), 0).r <= 11u);
    let river = mix(mix(r00, r10, f.x), mix(r01, r11, f.x), f.y);

    // Water: the game's water colour map, lit through two layers of the sea
    // normal map drifting in different directions, with a sun glint and a
    // slightly brighter sky reflection at grazing angles. Sampled
    // unconditionally: implicit-derivative sampling must stay in uniform control flow.
    let water = textureSample(watermap, clamp_sampler, uv).rgb;
    let wa = textureSample(water_normal, repeat_sampler, p / 260.0 + vec2<f32>(0.0045, 0.0015) * g.time).rgb * 2.0 - 1.0;
    let wb = textureSample(water_normal, repeat_sampler, p / 170.0 + vec2<f32>(-0.002, 0.0035) * g.time).rgb * 2.0 - 1.0;
    let wave_strength = clamp(0.8 - px, 0.0, 0.6);
    let wn = normalize(vec3<f32>((wa.x + wb.x) * 0.5 * wave_strength, 1.0, -(wa.y + wb.y) * 0.5 * wave_strength));
    var color = land;
    if (height < WATER_HEIGHT) {
        let depth = (WATER_HEIGHT - height) / WATER_HEIGHT;
        var sea = water * (0.92 + 0.1 * dot(wn, light)) * occlusion;
        if(g.quality.z>0.5){
        let fresnel = pow(1.0 - max(dot(wn, view), 0.0), 4.0);
        sea = mix(sea, vec3<f32>(0.55, 0.68, 0.80), fresnel * 0.35);
        let spec = pow(max(dot(reflect(-light, wn), view), 0.0), 40.0);
        sea += vec3<f32>(1.0, 0.95, 0.85) * spec * 0.12 * occlusion;
        }
        color = mix(land * 0.7, sea, clamp(0.45 + depth * 4.0, 0.0, 1.0));
    }

    // Overlays and borders belong to dry land only: coastal pixels of land
    // provinces that sit below sea level would otherwise leave pixel-stepped
    // edges in the water.
    let dry = smoothstep(WATER_HEIGHT - 0.4, WATER_HEIGHT + 0.3, height);

    // Province overlay (alpha = strength, set per map mode on the CPU).
    let id = prov(p);
    var pc = unpack4x8unorm(province_color[id]);
    // Occupied land: the occupier's colour in diagonal stripes over the owner's.
    let sc = unpack4x8unorm(stripe_color[id]);
    let su = (p.x + p.y) / g.stripe_period;
    let saa = max(fwidth(su) * 2.0, 0.02);
    if (sc.a > 0.0) {
        // Triangle wave with a one-pixel antialiased edge.
        let tri = abs(fract(su) - 0.5) * 2.0;
        let on = smoothstep(0.5 - saa, 0.5 + saa, tri);
        pc = vec4<f32>(mix(pc.rgb, sc.rgb, on), pc.a);
    }
    // Country colours stay readable over snow.
    color = mix(color, pc.rgb, min(pc.a * (g.overlay + 0.3 * snow), 1.0) * dry);
    // Night: darker and bluer away from the sun; city lights come on where the
    // colour map marks cities (its alpha), in the tiled city-light pattern.
    let day = daylight(p);
    let night = color * vec3<f32>(0.3, 0.36, 0.52);
    color = mix(night, color, day);
    color += lights.rgb * cm4.a * 1.8 * (1.0 - day) * dry * g.quality.w;

    // Rivers above the map-mode colour, as in the game.
    color = mix(color, vec3<f32>(0.18, 0.36, 0.52), 0.8 * smoothstep(0.4, 0.75, river) * dry * g.misc.z);

    // Borders with a constant on-screen width: compare ids around the pixel at
    // one and two-and-a-half screen pixels (converted to map pixels via the
    // screen-space derivative). Country borders get a dark core and a soft
    // shadow, state borders a pale line, province borders a thinner dark one.
    let info = controller[id];
    let own = info & 0xffffu;
    let state = info >> 16u;
    var core = 0.0;
    var halo = 0.0;
    var state_edge = 0.0;
    var province_edge = 0.0;
    // Front line: a country border where the provinces on both sides face an enemy.
    var front = 0.0;
    let my_front = (flags[id] & 2u) != 0u;
    // The player's own front-line assignment (bit 2), drawn as a green band.
    var assigned = 0.0;
    let my_assigned = (flags[id] & 4u) != 0u;
    let offs = array<vec2<f32>, 4>(vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0));
    for (var k = 0; k < 4; k++) {
        let near_id = prov(p + offs[k] * px * 0.9);
        let near = controller[near_id];
        if (near_id != id) {
            province_edge = 1.0;
            if ((near >> 16u) != state && (near & 0xffffu) == own) {
                state_edge = 1.0;
            }
        }
        let far = controller[prov(p + offs[k] * px * 2.4)] & 0xffffu;
        let other = near & 0xffffu;
        if (own != NONE && other != NONE && other != own) {
            core = 1.0;
            if (my_front && (flags[near_id] & 2u) != 0u) {
                front = 1.0;
            }
            if (my_assigned && (flags[near_id] & 8u) != 0u) {
                assigned = 1.0;
            }
        }
        if (own != NONE && far != NONE && far != own) {
            halo = 1.0;
        }
        // Our front band reaches about four screen pixels into our side.
        if (my_assigned) {
            let wide_id = prov(p + offs[k] * px * 4.5);
            if ((flags[wide_id] & 8u) != 0u) {
                assigned = 1.0;
            }
        }
    }
    let land_owned = select(0.0, 1.0, own != NONE) * dry;
    // Small provinces must be readable at the normal regional zoom, including
    // smaller windows. Fade them smoothly before the continental overview;
    // state borders remain visible farther out and brighter than province lines.
    let province_fade = 1.0 - smoothstep(0.45, 1.4, px);
    let state_fade = 1.0 - smoothstep(0.8, 1.8, px);
    color = mix(color, color * 0.5, province_edge * (1.0 - state_edge) * province_fade * land_owned);
    color = mix(color, mix(color, vec3<f32>(0.85, 0.85, 0.8), 0.55) * 0.8, state_edge * state_fade * land_owned);
    color = mix(color, color * 0.55, halo * (1.0 - core) * 0.8 * dry);
    color = mix(color, vec3<f32>(0.05, 0.05, 0.06), core * (1.0 - front) * 0.92 * dry);
    // Front lines in red, pulsing slowly.
    let pulse = 0.8 + 0.2 * sin(g.time * 3.0);
    color = mix(color, vec3<f32>(0.85, 0.12, 0.08) * pulse, front * dry);
    // Our assigned front, wider (the halo ring too) and green, over the red.
    let band = assigned * (1.0 - core * 0.5);
    color = mix(color, vec3<f32>(0.35, 0.9, 0.3) * (0.85 + 0.15 * pulse), band * dry);

    // Drifting clouds, only when zoomed far out (the game's strategic view),
    // with the game's fog noise as cloud shapes.
    // Two octaves: large soft banks with some broken edges.
    let cloud_a = textureSample(fow_noise, repeat_sampler, p / 2200.0 + vec2<f32>(0.0012, 0.0004) * g.time).r;
    let cloud_b = textureSample(fow_noise, repeat_sampler, p / 700.0 + vec2<f32>(0.0018, 0.0006) * g.time).r;
    let cloud = smoothstep(0.55, 0.85, cloud_a * 0.75 + cloud_b * 0.25) * g.misc.x;
    color = mix(color, vec3<f32>(0.88, 0.9, 0.94) * (0.55 + 0.45 * day), cloud * 0.5);

    // Fog of war: what the player cannot see is greyed out under a haze.
    let fog_n = textureSample(fow_noise, repeat_sampler, p / 260.0 + vec2<f32>(0.0005, 0.0) * g.time).r;
    if (g.misc.y > 0.5 && (flags[id] & 1u) == 0u) {
        let grey = vec3<f32>(dot(color, vec3<f32>(0.3, 0.55, 0.15)));
        // Light, like the game's: land loses some colour under a moving haze,
        // the sea only darkens a little.
        let haze = grey * 0.75 + vec3<f32>(0.12, 0.13, 0.15) * fog_n;
        color = mix(color, haze, mix(0.12, 0.38, dry));
    }

    let edge = max(province_edge, core);
    if (id == g.selected && id != 0u) {
        color = mix(color, vec3<f32>(1.0, 0.95, 0.6), 0.35 + 0.5 * edge);
    } else if (id == g.hovered && id != 0u) {
        color = mix(color, vec3<f32>(1.0), 0.12 + 0.4 * edge);
    }
    color = pow(max(color, vec3<f32>(0.0)), vec3<f32>(g.misc.w));
    return vec4<f32>(color, 1.0);
}
