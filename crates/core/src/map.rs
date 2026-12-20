//! Loads the province map: `definition.csv`, `provinces.bmp`, `adjacencies.csv`.
//! Pixel decoding, adjacency extraction and centroid computation run in parallel.

use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;

pub use aoww_data::map::{AirBaseLocation, KM_PER_PIXEL, MapData, ProvKind, ProvinceDef, Railway};

fn air_base_placements(
    text: &str,
    width: usize,
    height: usize,
    pixels: &[u16],
) -> Result<std::collections::BTreeMap<u32, AirBaseLocation>, String> {
    building_placements(text, width, height, pixels, "air_base")
}
fn building_placements(
    text: &str,
    width: usize,
    height: usize,
    pixels: &[u16],
    kind: &str,
) -> Result<std::collections::BTreeMap<u32, AirBaseLocation>, String> {
    let mut bases = std::collections::BTreeMap::new();
    for (line, record) in text.lines().enumerate() {
        let fields: Vec<_> = record.split('#').next().unwrap_or("").split(';').map(str::trim).collect();
        if fields.get(1).copied() != Some(kind) {
            continue;
        }
        let error = || format!("map/buildings.txt:{}: invalid {kind} placement", line + 1);
        if fields.len() < 7 || width == 0 || height == 0 || pixels.len() != width * height {
            return Err(error());
        }
        let state = fields.first().and_then(|s| s.parse::<u32>().ok()).filter(|&s| s > 0).ok_or_else(error)?;
        let x = fields
            .get(2)
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|x| x.is_finite() && *x >= 0.0 && *x < width as f32)
            .ok_or_else(error)?;
        let z = fields
            .get(4)
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|z| z.is_finite() && *z >= 0.0 && *z < height as f32)
            .ok_or_else(error)?;
        let Some(&prov) = pixels.get((height - 1 - aoww_types::cast::f32_to_usize(z)) * width + aoww_types::cast::f32_to_usize(x)) else {
            return Err(error());
        };
        let province = prov as u32;
        if bases.insert(state, AirBaseLocation { province, position: (x, height as f32 - z) }).is_some() {
            return Err(format!("map/buildings.txt:{}: duplicate {kind} for state {state}", line + 1));
        }
    }
    Ok(bases)
}

fn rgb_key(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) << 16 | (g as u32) << 8 | b as u32
}

fn load_definitions(path: &Path) -> Result<Vec<ProvinceDef>, String> {
    let text = crate::pdx::read_text(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let unknown = ProvinceDef { rgb: [0, 0, 0], kind: ProvKind::Unknown, coastal: false, terrain: String::new(), continent: 0 };
    let mut defs: Vec<ProvinceDef> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split(';').collect();
        let [f0, f1, f2, f3, f4, f5, f6, f7, ..] = f.as_slice() else {
            continue;
        };
        let Ok(id) = f0.trim().parse::<usize>() else { continue };
        let num = |s: &str| s.trim().parse::<u8>().unwrap_or(0);
        let kind = match f4.trim() {
            "land" => ProvKind::Land,
            "sea" => ProvKind::Sea,
            "lake" => ProvKind::Lake,
            _ => ProvKind::Unknown,
        };
        // Refuse before allocating: a hostile id would otherwise size the table.
        if id >= u16::MAX as usize {
            return Err("too many provinces for u16 pixel ids".into());
        }
        if defs.len() <= id {
            defs.resize(id + 1, unknown.clone());
        }
        if let Some(slot) = defs.get_mut(id) {
            *slot = ProvinceDef {
                rgb: [num(f1), num(f2), num(f3)],
                kind: if id == 0 { ProvKind::Unknown } else { kind },
                coastal: f5.trim() == "true",
                terrain: f6.trim().to_owned(),
                continent: f7.trim().parse().unwrap_or(0),
            };
        }
    }
    if defs.len() > u16::MAX as usize {
        return Err("too many provinces for u16 pixel ids".into());
    }
    Ok(defs)
}

pub use aoww_data::map::{BmpLayout, bmp_layout};

fn load_bmp_ids(path: &Path, color_to_id: &HashMap<u32, u16>) -> Result<(usize, usize, Vec<u16>), String> {
    let f = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let rd32 = |o: usize| -> Option<i32> {
        let arr: [u8; 4] = f.get(o..o + 4)?.try_into().ok()?;
        Some(i32::from_le_bytes(arr))
    };
    if f.len() < 54 || f.get(0..2) != Some(b"BM".as_slice()) {
        return Err("provinces.bmp: not a BMP file".into());
    }
    let Some(bpp_bytes) = f.get(28..30).and_then(|s| <[u8; 2]>::try_from(s).ok()) else {
        return Err("provinces.bmp: truncated".into());
    };
    let bpp = u16::from_le_bytes(bpp_bytes);
    if bpp != 24 || rd32(30) != Some(0) {
        return Err(format!("provinces.bmp: expected uncompressed 24-bit, got {bpp}-bit"));
    }
    let BmpLayout { offset, width, height, stride, bottom_up } = bmp_layout(&f, 3).map_err(|why| format!("provinces.bmp: {why}"))?;
    let mut pixels = vec![0u16; width * height];
    pixels.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        let src_y = if bottom_up { height - 1 - y } else { y };
        let Some(src) = f.get(offset + src_y * stride..).and_then(|s| s.get(..width * 3)) else {
            return;
        };
        // Provinces come in long horizontal runs, so cache the previous lookup.
        let mut last_key = u32::MAX;
        let mut last_id = 0u16;
        for (out, &[b, g, r]) in row.iter_mut().zip(src.as_chunks::<3>().0) {
            let key = rgb_key(r, g, b);
            if key != last_key {
                last_key = key;
                last_id = color_to_id.get(&key).copied().unwrap_or(0);
            }
            *out = last_id;
        }
    });
    Ok((width, height, pixels))
}

fn load_adjacency_rules(path: &Path) -> (Vec<(u32, u32)>, Vec<(u32, u32)>) {
    let mut add = Vec::new();
    let mut remove = Vec::new();
    let Ok(text) = crate::pdx::read_text(path) else { return (add, remove) };
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(';').collect();
        let [f0, f1, f2, ..] = f.as_slice() else {
            continue;
        };
        let (Ok(a), Ok(b)) = (f0.trim().parse::<i64>(), f1.trim().parse::<i64>()) else { continue };
        if a < 0 || b < 0 {
            continue;
        }
        // An id past u32 names no province: skip the damaged line.
        let (Ok(a), Ok(b)) = (u32::try_from(a), u32::try_from(b)) else { continue };
        let pair = (a.min(b), a.max(b));
        if f2.trim() == "impassable" {
            remove.push(pair);
        } else {
            add.push(pair);
        }
    }
    (add, remove)
}

pub fn load(game_dir: &Path) -> Result<MapData, String> {
    let mounted = crate::data_mount::mount(game_dir)?;
    load_mounted(&mounted)
}

/// Parse the actual resource tree of an explicit DLC snapshot.
pub fn load_mounted(mounted: &crate::data_mount::MountedData) -> Result<MapData, String> {
    mounted.fingerprint.validate()?;
    let game_dir = mounted.root.as_path();
    let map_dir = game_dir.join("map");
    let defs = load_definitions(&map_dir.join("definition.csv"))?;
    let color_to_id: HashMap<u32, u16> =
        defs.iter().enumerate().skip(1).map(|(id, d)| (rgb_key(d.rgb[0], d.rgb[1], d.rgb[2]), aoww_types::cast::to_u16(id))).collect();
    let (width, height, pixels) = load_bmp_ids(&map_dir.join("provinces.bmp"), &color_to_id)?;
    let n = defs.len();

    // Neighbouring pixel pairs with different ids, per row, then merged.
    // The map wraps horizontally, so the last column touches the first.
    let mut pairs: Vec<(u32, u32)> = (0..height)
        .into_par_iter()
        .flat_map_iter(|y| {
            let row = pixels.get(y * width..).and_then(|s| s.get(..width)).unwrap_or(&[]);
            let below = (y + 1 < height).then(|| pixels.get((y + 1) * width..).and_then(|s| s.get(..width)).unwrap_or(&[]));
            let mut out = Vec::new();
            let mut last = (u32::MAX, u32::MAX);
            let mut push = |a: u16, b: u16| {
                if a != b && a != 0 && b != 0 {
                    let p = (a.min(b) as u32, a.max(b) as u32);
                    if p != last {
                        out.push(p);
                        last = p;
                    }
                }
            };
            for (x, &a) in row.iter().enumerate() {
                if let Some(&next) = row.get((x + 1) % width) {
                    push(a, next);
                }
                if let Some(&b) = below.and_then(|b_row| b_row.get(x)) {
                    push(a, b);
                }
            }
            out
        })
        .collect();
    let (add, remove) = load_adjacency_rules(&map_dir.join("adjacencies.csv"));
    pairs.extend(add.into_iter().filter(|&(a, b)| (b as usize) < n && a != b));
    pairs.par_sort_unstable();
    pairs.dedup();
    if !remove.is_empty() {
        let remove: std::collections::HashSet<_> = remove.into_iter().collect();
        pairs.retain(|p| !remove.contains(p));
    }

    // Centroids and sizes: per-chunk accumulation reduced element-wise.
    let sums = pixels
        .par_chunks(width * 16)
        .enumerate()
        .fold(
            || vec![(0u64, 0u64, 0u32); n],
            |mut acc, (ci, chunk)| {
                let y0 = ci * 16;
                for (i, &id) in chunk.iter().enumerate() {
                    if let Some(e) = acc.get_mut(id as usize) {
                        e.0 += (i % width) as u64;
                        e.1 += (y0 + i / width) as u64;
                        e.2 += 1;
                    }
                }
                acc
            },
        )
        .reduce(
            || vec![(0u64, 0u64, 0u32); n],
            |mut a, b| {
                for (x, y) in a.iter_mut().zip(b) {
                    x.0 += y.0;
                    x.1 += y.1;
                    x.2 += y.2;
                }
                a
            },
        );
    let centroid: Vec<(f32, f32)> = sums
        .iter()
        .map(|&(sx, sy, c)| {
            if c == 0 {
                (0.0, 0.0)
            } else {
                (aoww_types::cast::f64_to_f32(sx as f64 / f64::from(c)), aoww_types::cast::f64_to_f32(sy as f64 / f64::from(c)))
            }
        })
        .collect();
    let pixel_count: Vec<u32> = sums.iter().map(|s| s.2).collect();

    // Build symmetric CSR.
    let mut degree = vec![0u32; n + 1];
    for &(a, b) in &pairs {
        if let Some(slot) = degree.get_mut(a as usize) {
            *slot += 1;
        }
        if let Some(slot) = degree.get_mut(b as usize) {
            *slot += 1;
        }
    }
    let mut adj_start = vec![0u32; n + 1];
    for p in 0..n {
        if let (Some(&prev), Some(&deg)) = (adj_start.get(p), degree.get(p))
            && let Some(next) = adj_start.get_mut(p + 1)
        {
            *next = prev + deg;
        }
    }
    let mut fill = adj_start.clone();
    let mut adj = vec![0u32; pairs.len() * 2];
    for &(a, b) in &pairs {
        if let Some(pos) = fill.get_mut(a as usize) {
            if let Some(slot) = adj.get_mut(*pos as usize) {
                *slot = b;
            }
            *pos += 1;
        }
        if let Some(pos) = fill.get_mut(b as usize) {
            if let Some(slot) = adj.get_mut(*pos as usize) {
                *slot = a;
            }
            *pos += 1;
        }
    }
    for p in 0..n {
        if let (Some(&s), Some(&e)) = (adj_start.get(p), adj_start.get(p + 1))
            && let Some(slice) = adj.get_mut(s as usize..e as usize)
        {
            slice.sort_unstable();
        }
    }
    let half_w = width as f64 / 2.0;
    let adj_len_m: Vec<u32> = (0..n)
        .flat_map(|p| {
            let s = adj_start.get(p).copied().unwrap_or(0) as usize..adj_start.get(p + 1).copied().unwrap_or(0) as usize;
            let adj = &adj;
            let centroid = &centroid;
            s.map(move |i| {
                let (ax, ay) = centroid.get(p).copied().unwrap_or((0.0, 0.0));
                let (bx, by) = adj.get(i).and_then(|&q| centroid.get(q as usize).copied()).unwrap_or((0.0, 0.0));
                let mut dx = (ax - bx).abs() as f64;
                if dx > half_w {
                    dx = width as f64 - dx; // across the date line
                }
                let dy = (ay - by) as f64;
                aoww_types::cast::f64_to_u32(((dx * dx + dy * dy).sqrt() * KM_PER_PIXEL * 1000.0).max(1000.0))
            })
        })
        .collect();

    let railways = load_railways(&game_dir.join("map/railways.txt"), n);
    let supply_nodes = load_supply_nodes(&game_dir.join("map/supply_nodes.txt"), n);
    // Supply-node model positions from buildings.txt (one per land province),
    // else the centroid. The file's z axis counts up from the bottom of the map.
    let mut node_pos = centroid.clone();
    let mut air_bases = Default::default();
    let mut rocket_sites = Default::default();
    let mut building_spawn_points = std::collections::BTreeMap::new();
    let buildings_path = game_dir.join("map/buildings.txt");
    if buildings_path.exists() {
        let text = crate::pdx::read_text(&buildings_path).map_err(|e| format!("{}: {e}", buildings_path.display()))?;
        air_bases = air_base_placements(&text, width, height, &pixels)?;
        rocket_sites = building_placements(&text, width, height, &pixels, "rocket_site_spawn")?;
        let spawn_types = text
            .lines()
            .filter_map(|line| line.split(';').nth(1))
            .map(str::trim)
            .filter(|key| key.ends_with("_spawn"))
            .collect::<std::collections::BTreeSet<_>>();
        for kind in spawn_types {
            let mut sites = std::collections::BTreeMap::<u32, Vec<AirBaseLocation>>::new();
            for (number, line) in text.lines().enumerate() {
                let f = line.split(';').map(str::trim).collect::<Vec<_>>();
                if f.get(1).copied() != Some(kind) {
                    continue;
                }
                let error = || format!("map/buildings.txt:{}: invalid fixed spawn {kind}", number + 1);
                let state = f.first().and_then(|v| v.parse::<u32>().ok()).filter(|n| *n > 0).ok_or_else(error)?;
                let x = f
                    .get(2)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite() && *v >= 0.0 && *v < width as f32)
                    .ok_or_else(error)?;
                let z = f
                    .get(4)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite() && *v >= 0.0 && *v < height as f32)
                    .ok_or_else(error)?;
                let Some(&prov) = pixels.get((height - 1 - aoww_types::cast::f32_to_usize(z)) * width + aoww_types::cast::f32_to_usize(x))
                else {
                    return Err(error());
                };
                let province = prov as u32;
                sites.entry(state).or_default().push(AirBaseLocation { province, position: (x, height as f32 - z) });
            }
            building_spawn_points.insert(kind.to_owned(), sites);
        }
        for line in text.lines() {
            let f: Vec<&str> = line.split(';').collect();
            let [_, f1, f2, _, f4, ..] = f.as_slice() else {
                continue;
            };
            if f1.trim() != "supply_node" {
                continue;
            }
            let (Ok(x), Ok(z)) = (f2.trim().parse::<f32>(), f4.trim().parse::<f32>()) else { continue };
            let (px, py) = (aoww_types::cast::f32_to_usize(x), height.saturating_sub(1 + aoww_types::cast::f32_to_usize(z)));
            if px < width && py < height {
                let p = pixels.get(py * width + px).copied().unwrap_or(0) as usize;
                if let Some(slot) = node_pos.get_mut(p) {
                    *slot = (x, height as f32 - z);
                }
            }
        }
    }

    let (rail_start, rail_adj, rail_level) = build_rail_graph(&railways, n);

    let mut map = MapData {
        sea_passages: crate::sea_passage::load(game_dir)?,
        width,
        height,
        defs,
        pixels,
        adj_start,
        adj,
        adj_len_m,
        centroid,
        pixel_count,
        railways,
        supply_nodes,
        node_pos,
        air_bases,
        rocket_sites,
        building_spawn_points,
        rail_start,
        rail_adj,
        rail_level,
        river_edges: Default::default(),
    };
    // Rivers last, as before, once the adjacency is final: the CSR-aligned lookup is built from it.
    let river_edges = load_river_edges(&map_dir.join("rivers.bmp"), width, height, &map.pixels);
    map.set_river_edges(river_edges);
    Ok(map)
}

/// Reads `rivers.bmp` (8-bit indexed, the size of `provinces.bmp`). A border
/// pixel pair of two provinces counts when either pixel has a river index
/// (below 254, the land and water background). A missing or mismatched file
/// gives no rivers, reported once.
fn load_river_edges(path: &Path, width: usize, height: usize, pixels: &[u16]) -> Vec<(u32, u32, u8)> {
    let report = |why: &str| {
        diag!("rivers.bmp ignored: {why}");
        Vec::new()
    };
    let Ok(f) = std::fs::read(path) else { return report("missing") };
    if f.len() < 54 || f.get(0..2) != Some(b"BM".as_slice()) {
        return report("not a BMP file");
    }
    let rd32 = |o: usize| -> Option<i32> {
        let arr: [u8; 4] = f.get(o..o + 4)?.try_into().ok()?;
        Some(i32::from_le_bytes(arr))
    };
    let Some(bpp_bytes) = f.get(28..30).and_then(|s| <[u8; 2]>::try_from(s).ok()) else {
        return report("truncated");
    };
    let bpp = u16::from_le_bytes(bpp_bytes);
    if bpp != 8 || rd32(30) != Some(0) {
        return report("expected uncompressed 8-bit");
    }
    let layout = match bmp_layout(&f, 1) {
        Ok(layout) => layout,
        Err(why) => return report(why),
    };
    if layout.width != width || layout.height != height {
        return report("size differs from provinces.bmp");
    }
    if pixels.len() != width * height {
        return report("truncated");
    }
    let BmpLayout { offset, stride, bottom_up, .. } = layout;
    let index = |x: usize, y: usize| -> u8 {
        let src_y = if bottom_up { height - 1 - y } else { y };
        f.get(offset + src_y * stride + x).copied().unwrap_or(255)
    };
    let found: Vec<((u32, u32), u8)> = (0..height)
        .into_par_iter()
        .flat_map_iter(|y| {
            let mut out = Vec::new();
            for x in 0..width {
                let a = pixels.get(y * width + x).copied().unwrap_or(0);
                let mut check = |bx: usize, by: usize| {
                    let b = pixels.get(by * width + bx).copied().unwrap_or(0);
                    if a == b || a == 0 || b == 0 {
                        return;
                    }
                    let river = [index(x, y), index(bx, by)].into_iter().filter(|&i| i < 254).max();
                    if let Some(i) = river {
                        out.push(((a.min(b) as u32, a.max(b) as u32), i));
                    }
                };
                check((x + 1) % width, y);
                if y + 1 < height {
                    check(x, y + 1);
                }
            }
            out
        })
        .collect();
    let mut edges = std::collections::BTreeMap::<(u32, u32), u8>::new();
    for (pair, i) in found {
        let e = edges.entry(pair).or_insert(i);
        *e = (*e).max(i);
    }
    edges.into_iter().map(|((a, b), i)| (a, b, i)).collect()
}

pub use aoww_world_init::geography::build_rail_graph;

/// `map/railways.txt`: one line per railway, `level count p1 p2 ... pn`.
fn load_railways(path: &Path, n: usize) -> Vec<Railway> {
    let Ok(text) = crate::pdx::read_text(path) else { return Vec::new() };
    text.lines()
        .filter_map(|line| {
            let nums: Vec<u32> = line.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            let (&level, rest) = nums.split_first()?;
            let (&count, provs) = rest.split_first()?;
            let provinces: Vec<u32> = provs.iter().take(count as usize).copied().filter(|&p| (p as usize) < n).collect();
            (provinces.len() >= 2).then_some(Railway { level: aoww_types::cast::to_u8(level.min(255)), provinces })
        })
        .collect()
}

/// `map/supply_nodes.txt`: one hub per line, `level province`.
fn load_supply_nodes(path: &Path, n: usize) -> Vec<(u8, u32)> {
    let Ok(text) = crate::pdx::read_text(path) else { return Vec::new() };
    text.lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace().filter_map(|t| t.parse::<u32>().ok());
            let (level, p) = (it.next()?, it.next()?);
            ((p as usize) < n).then_some((aoww_types::cast::to_u8(level.min(255)), p))
        })
        .collect()
}

#[cfg(feature = "test-support")]
#[path = "testkit/map_runtime.rs"]
pub mod test_runtime;
