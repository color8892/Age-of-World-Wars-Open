use super::{Camera, MapTextures, OBJECT_MAX_DIST, Renderer, battles, objects, supply};
use crate::assets::{self, image::Image};
use crate::game_data::GameData;
use crate::render::{MapMode, Snapshot};
use crate::sim::{NONE, World};
use glam::Vec2;
use std::path::Path;
use std::time::Instant;

/// Maps `terrain.bmp` palette indices to atlas tiles, from `common/terrain/*.txt`
/// entries of the form `name = { color = { N } texture = T ... }`.
pub(super) fn load_tile_table(game_dir: &Path) -> [u32; 256] {
    fn walk(b: &crate::pdx::Block, table: &mut [u32; 256]) {
        for item in &b.items {
            let Some(blk) = item.value.as_block() else { continue };
            let color = blk.get_block("color").and_then(|c| c.values().next()).and_then(|v| v.as_i64());
            let texture = blk.get_i64("texture");
            if let (Some(c), Some(t)) = (color, texture) {
                if let Some(slot) = usize::try_from(c).ok().and_then(|index| table.get_mut(index)).filter(|slot| **slot == 255) {
                    *slot = aoww_types::cast::to_u32(t.clamp(0, 255));
                }
            } else {
                walk(blk, table);
            }
        }
    }
    let mut table = [255u32; 256];
    if let Ok(text) = crate::pdx::read_text(&game_dir.join("common/terrain/00_terrain.txt")) {
        walk(&crate::pdx::parse(&text).0, &mut table);
    }
    // Unmapped indices (and lakes, texture 255) fall back to the plains tile.
    for t in table.iter_mut() {
        if *t > 15 {
            *t = 0;
        }
    }
    table
}

pub(super) fn load_map_textures(game_dir: &Path, world: &World) -> Result<MapTextures, String> {
    let map = crate::query::app::map_geometry(world);
    let bmp = |name: &str| assets::bmp::load(&game_dir.join("map").join(name));
    let mut heightmap_out = None;
    let mut terrain_out = None;
    let mut rivers_out = None;
    let mut normals_out = None;
    let mut tile_table_out = None;
    let mut dds_out = None;
    // `in_place_scope`: `rayon::scope` would move this body onto a pool worker.
    rayon::in_place_scope(|s| {
        s.spawn(|_| {
            heightmap_out = Some(bmp("heightmap.bmp").map(|height_bmp| {
                height_bmp.data.iter().map(|&i| height_bmp.palette.get(i as usize).map_or(i, |p| p[0])).collect::<Vec<u8>>()
            }));
        });
        s.spawn(|_| {
            terrain_out = Some(bmp("terrain.bmp").map(|b| b.data));
        });
        s.spawn(|_| {
            rivers_out = Some(bmp("rivers.bmp").map(|b| b.data));
        });
        s.spawn(|_| {
            normals_out = Some(bmp("world_normal.bmp").map(|normal_bmp| {
                let mut normals = Image::new(aoww_types::cast::to_u32(normal_bmp.width), aoww_types::cast::to_u32(normal_bmp.height));
                for (d, s) in normals.rgba.as_chunks_mut::<4>().0.iter_mut().zip(normal_bmp.data.as_chunks::<3>().0) {
                    d.copy_from_slice(&[s[0], s[1], s[2], 255]);
                }
                normals
            }));
        });
        s.spawn(|_| {
            tile_table_out = Some(load_tile_table(game_dir));
        });
        // Keep `assets::image::load` (and its `usage_log` recording) on the caller thread.
        let dds = |p: &str| assets::image::load(game_dir, p);
        dds_out = Some((|| -> Result<_, String> {
            Ok((
                dds("map/terrain/colormap_rgb_cityemissivemask_a.dds")?,
                dds("map/terrain/colormap_water_0.dds")?,
                dds("map/terrain/atlas0.dds")?,
                dds("map/terrain/atlas_normal0.dds")?,
                dds("map/terrain/lean1.dds")?,
                dds("map/terrain/fow_noise_0.dds")?,
                dds("map/terrain/citylights_rgb_snowmask_a_0.dds")?,
            ))
        })());
    });
    let (colormap, watermap, atlas, atlas_normal, water_normal, fow_noise, citylights) = dds_out.ok_or("missing DDS map textures")??;
    Ok(MapTextures {
        width: aoww_types::cast::to_u32(map.width),
        height: aoww_types::cast::to_u32(map.height),
        heightmap: heightmap_out.ok_or("missing heightmap")??,
        terrain: terrain_out.ok_or("missing terrain")??,
        rivers: rivers_out.ok_or("missing rivers")??,
        provinces: map.pixels.clone(),
        colormap,
        watermap,
        atlas,
        atlas_normal,
        water_normal,
        fow_noise,
        citylights,
        normals: normals_out.ok_or("missing normals")??,
        tile_of_terrain: tile_table_out.ok_or("missing tile table")?,
    })
}

/// Per-province overlay colours for the GPU (R in the low byte, A = strength).
pub(super) fn province_colors(world: &World, snap: &Snapshot, player: u16, mode: MapMode) -> Vec<u32> {
    crate::query::app::province_colors(&crate::query::RULES, world, snap, player, mode)
}

/// Occupier colours for the diagonal stripes (political map mode only).
pub(super) fn stripe_colors(world: &World, snap: &Snapshot, mode: MapMode) -> Vec<u32> {
    crate::query::app::stripe_colors(world, snap, mode)
}

/// State index of every province (`u32::MAX` if none).
pub(super) fn province_states(data: &GameData, n: usize) -> Vec<u32> {
    let mut prov_state = vec![u32::MAX; n];
    for (i, s) in data.states.iter().enumerate() {
        for &p in &s.provinces {
            if let Some(slot) = prov_state.get_mut(p as usize) {
                *slot = aoww_types::cast::to_u32(i);
            }
        }
    }
    prov_state
}

/// Per province: bit 0 visible to `player` (within two provinces of land it
/// controls, as the game's fog of war roughly allows), bit 1 on a front line,
/// bit 2 on the player's border with a country it holds a front line against.
/// With the fog switched off everything counts as visible.
pub(super) fn province_flags(world: &World, snap: &Snapshot, player: u16, fog: bool) -> Vec<u32> {
    crate::query::app::province_flags(world, snap, player, fog)
}

/// Per province for the GPU: controller in the low 16 bits, state index in the high 16.
pub(super) fn upload_provinces(
    r: &mut Renderer,
    world: &World,
    snap: &Snapshot,
    player: u16,
    mode: MapMode,
    prov_state: &[u32],
    flags: &[u32],
) {
    let colors = province_colors(world, snap, player, mode);
    let controller = crate::query::app::province_controllers(world, snap, prov_state);
    r.update_provinces(&colors, &controller, &stripe_colors(world, snap, mode), flags);
    r.supply_mode = mode == MapMode::Supply;
    let map = crate::query::app::map_geometry(world);
    let mut rails = supply::rails(map, snap, player);
    let mut hubs = supply::hubs(map, snap, prov_state, player);
    let (foreign_rails, foreign_hubs) =
        supply::foreign_overlay(map, &crate::query::client::foreign_supply_map(&crate::query::RULES, world, player));
    rails.extend(foreign_rails);
    hubs.extend(foreign_hubs);
    r.set_supply(&rails, &hubs);
}

/// The part of the map the camera sees, as fractions of the map size
/// (x0, y0, x1, y1); corners that miss the ground are ignored.
pub(super) fn view_fraction(cam: &Camera, (w, h): (u32, u32)) -> Option<[f32; 4]> {
    let size = Vec2::new(w as f32, h as f32);
    let pts: Vec<Vec2> = [(0.0, 0.0), (size.x, 0.0), (0.0, size.y), (size.x, size.y), (size.x / 2.0, 0.0)]
        .iter()
        .filter_map(|&(x, y)| cam.pick(Vec2::new(x, y), size))
        .collect();
    if pts.len() < 2 {
        return None;
    }
    let first = *pts.first()?;
    let (mut lo, mut hi) = (first, first);
    for p in &pts {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let m = cam.map_size;
    Some([lo.x / m.x, lo.y / m.y, hi.x / m.x, hi.y / m.y])
}

/// Green arrows for the player's move orders: one per (location, target) pair.
pub(super) fn order_arrows(snap: &Snapshot, positions: &[[f32; 3]], map_w: f32, player: u16) -> Vec<battles::BattleInstance> {
    let mut pairs: Vec<(u32, u32)> = snap
        .units
        .iter()
        // Front-line divisions show as the front band instead, as in the game.
        .filter(|u| u.owner == player && u.front == NONE && u.order != u32::MAX && u.order != u.loc)
        .map(|u| (u.loc, u.order))
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    pairs
        .iter()
        .filter_map(|&(from, to)| {
            let &[x, _, z] = positions.get(to as usize)?;
            let &[fx, _, fz] = positions.get(from as usize)?;
            let fx = fx + ((x - fx) / map_w).round() * map_w;
            Some(battles::BattleInstance { pos: [x, z], from: [fx, fz], progress: 0, side: 3 })
        })
        .collect()
}

/// Outline of a selection box being dragged.
/// A thick polyline over the overlay, with an arrowhead at the end for an offence line.
pub(super) fn draw_plan_line(canvas: &mut Image, points: &[Vec2], color: [u8; 3], arrow: bool) {
    let mut put = |x: i64, y: i64| {
        for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (x, y) = (x + dx, y + dy);
            if x >= 0 && y >= 0 && x < i64::from(canvas.width) && y < i64::from(canvas.height) {
                let o = (aoww_types::cast::to_usize(y) * canvas.width as usize + aoww_types::cast::to_usize(x)) * 4;
                canvas.set_at(o, [color[0], color[1], color[2], 255]);
            }
        }
    };
    let mut segment = |a: Vec2, b: Vec2| {
        let steps = aoww_types::cast::f32_to_i64(a.distance(b).ceil().max(1.0));
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = a.lerp(b, t);
            put(aoww_types::cast::f32_to_i64(p.x), aoww_types::cast::f32_to_i64(p.y));
        }
    };
    for (&a, &b) in points.iter().zip(points.iter().skip(1)) {
        segment(a, b);
    }
    if arrow
        && points.len() >= 2
        && let (Some(&end), Some(&first)) = (points.last(), points.first())
    {
        // Direction from a point some pixels back, so short legs do not flip it.
        let back = points.iter().rev().find(|p| p.distance(end) >= 10.0).copied().unwrap_or(first);
        let dir = (end - back).normalize_or_zero();
        let side = Vec2::new(-dir.y, dir.x);
        segment(end, end - dir * 14.0 + side * 7.0);
        segment(end, end - dir * 14.0 - side * 7.0);
    }
}

/// The colour of a drawn line: blue front lines, green fallback lines, orange
/// offensive lines and spearheads; a line waiting to be executed is paler.
pub(super) fn plan_color(kind: crate::sim::LineKind, active: bool) -> [u8; 3] {
    use crate::sim::LineKind;
    let base = match kind {
        LineKind::Front => [80, 150, 240],
        LineKind::Fallback => [90, 200, 120],
        LineKind::Offensive => [235, 110, 40],
        LineKind::Spearhead => [235, 60, 60],
        LineKind::AreaDefense => [180, 150, 235],
    };
    if active { base } else { base.map(|c| c / 2 + 110) }
}

/// A dashed polyline (6 px on, 6 px off), for the advance forecast.
pub(super) fn draw_dashed_line(canvas: &mut Image, points: &[Vec2], color: [u8; 3]) {
    for (&a, &b) in points.iter().zip(points.iter().skip(1)) {
        let len = a.distance(b);
        let n = aoww_types::cast::f32_to_i32((len / 12.0).ceil().max(1.0));
        for i in 0..n {
            let t0 = (i as f32 * 12.0 / len).min(1.0);
            let t1 = (i as f32 * 12.0 + 6.0).min(len) / len;
            draw_plan_line(canvas, &[a.lerp(b, t0), a.lerp(b, t1)], color, false);
        }
    }
}

pub(super) fn draw_box(canvas: &mut Image, a: Vec2, b: Vec2) {
    let (lo, hi) = (a.min(b), a.max(b));
    let mut put = |x: i64, y: i64| {
        if x >= 0 && y >= 0 && x < i64::from(canvas.width) && y < i64::from(canvas.height) {
            let o = (aoww_types::cast::to_usize(y) * canvas.width as usize + aoww_types::cast::to_usize(x)) * 4;
            canvas.set_at(o, [150, 230, 130, 255]);
        }
    };
    for x in aoww_types::cast::f32_to_i64(lo.x)..=aoww_types::cast::f32_to_i64(hi.x) {
        put(x, aoww_types::cast::f32_to_i64(lo.y));
        put(x, aoww_types::cast::f32_to_i64(hi.y));
    }
    for y in aoww_types::cast::f32_to_i64(lo.y)..=aoww_types::cast::f32_to_i64(hi.y) {
        put(aoww_types::cast::f32_to_i64(lo.x), y);
        put(aoww_types::cast::f32_to_i64(hi.x), y);
    }
}

/// Loads the 3D map objects, reporting how many and how long.
/// Also resolves each country's infantry model (loaded now, so the geometry
/// is complete before it goes to the GPU).
pub(super) fn load_objects(
    game_dir: &Path,
    world: &World,
    data: &GameData,
    textures: &MapTextures,
) -> (objects::ObjectSet, Vec<Option<(usize, f32)>>) {
    let t = Instant::now();
    let map = crate::query::app::map_geometry(world);
    let mut set = objects::ObjectSet::load(game_dir, (map.width, map.height), &textures.heightmap, &textures.colormap);
    let tags: Vec<String> = crate::query::presentation::country_catalog_tags(data);
    let soldiers = objects::infantry_models(game_dir, &tags, &set).iter().map(|n| set.model(n)).collect::<Vec<_>>();
    println!(
        "3D objects: {} placed, {} models, {} textures, {} triangles in {:.0} ms",
        set.total,
        set.models.len(),
        set.textures.len(),
        set.indices.len() / 3,
        t.elapsed().as_secs_f64() * 1000.0
    );
    (set, soldiers)
}

/// A soldier of the controlling country's style at every province holding
/// divisions (hidden in the fog of war unless they are the player's).
pub(super) fn soldier_instances(
    world: &World,
    snap: &Snapshot,
    positions: &[[f32; 3]],
    soldiers: &[Option<(usize, f32)>],
    flags: &[u32],
    player: u16,
) -> Vec<(usize, objects::ObjectInstance)> {
    crate::query::presentation::visible_counters(&crate::query::RULES, world, snap, flags, player)
        .into_iter()
        .filter_map(|counter| {
            let (m, scale) = (*soldiers.get(counter.country as usize)?)?;
            let [x, _, z] = *positions.get(counter.province)?;
            // Just in front of (south of) the counter's anchor, facing the camera.
            Some((m, objects::ObjectInstance { pos: [x, z + 1.5], rot: 0.0, scale: scale * SOLDIER_SCALE }))
        })
        .collect()
}

/// Soldier models are ~7 units tall; this keeps them twice the size of a small town.
pub(super) const SOLDIER_SCALE: f32 = 0.7;

/// Hands the renderer the objects around the camera (none when zoomed out).
pub(super) fn update_objects(
    r: &mut Renderer,
    set: &objects::ObjectSet,
    extra: &[(usize, objects::ObjectInstance)],
    cam: &Camera,
    scratch: &mut (Vec<objects::ObjectInstance>, Vec<(usize, u32, u32)>),
    show: &objects::ObjectLayers,
) {
    let (instances, ranges) = scratch;
    instances.clear();
    ranges.clear();
    if cam.dist < OBJECT_MAX_DIST
        && let Some(v) = view_fraction(cam, r.size())
    {
        let m = cam.map_size;
        let pad = 12.0;
        set.visible((v[0] * m.x - pad, v[1] * m.y - pad), (v[2] * m.x + pad, v[3] * m.y + pad), extra, instances, ranges, show);
    }
    r.set_object_instances(instances, ranges);
}
