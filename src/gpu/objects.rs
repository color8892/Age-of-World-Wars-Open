//! 3D map objects from the game's own models: forests where `map/trees.bmp`
//! marks them, and city buildings where the colour map's city mask marks
//! urban land, styled by `map/cities.bmp` and `map/cities.txt`. Model names
//! resolve through `gfx/entities` (`entity` in `.asset`, `pdxmesh` in `.gfx`).

use crate::assets::image::{self, Image};
use crate::assets::mesh;
use std::collections::HashMap;
use std::path::Path;

/// Instances are bucketed into square cells of this many map pixels, so a
/// frame only gathers the ones near the camera.
const CELL: f32 = 64.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ObjectVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ObjectInstance {
    /// Map pixels (x, z); height comes from the heightmap in the shader.
    pub pos: [f32; 2],
    /// Rotation about the vertical axis (radians) and uniform scale.
    pub rot: f32,
    pub scale: f32,
}

pub struct Part {
    pub first_index: u32,
    pub index_count: u32,
    pub base_vertex: i32,
    /// Index into `ObjectSet::textures`.
    pub texture: usize,
}

pub struct ObjectSet {
    pub vertices: Vec<ObjectVertex>,
    pub indices: Vec<u32>,
    pub textures: Vec<Image>,
    /// Parts of each model.
    pub models: Vec<Vec<Part>>,
    pub model_names: Vec<String>,
    cols: usize,
    rows: usize,
    /// Per model, per cell (row-major): instances.
    cells: Vec<Vec<Vec<ObjectInstance>>>,
    pub total: usize,
    game_dir: std::path::PathBuf,
    table: HashMap<String, ModelDef>,
    anims: HashMap<String, String>,
    model_of: HashMap<String, Option<(usize, f32)>>,
    tex_of: HashMap<String, usize>,
}

/// A model definition: mesh file, scale, and the idle animation (by name) that
/// poses a skinned model.
#[derive(Clone)]
struct ModelDef {
    file: String,
    scale: f32,
    idle: Option<String>,
}

/// Model name -> definition, from every `pdxmesh` in `gfx/entities/*.gfx` and
/// every `entity` in `gfx/entities/*.asset` (entity scale times mesh scale);
/// and animation name -> `.anim` file, from `animation` blocks in the
/// `.asset` files under `gfx/models`.
fn model_table(game_dir: &Path) -> (HashMap<String, ModelDef>, HashMap<String, String>) {
    fn walk<'a>(b: &crate::pdx::Block<'a>, key: &str, out: &mut Vec<crate::pdx::Block<'a>>) {
        for item in &b.items {
            if let Some(blk) = item.value.as_block() {
                if item.key.is_some_and(|k| k.eq_ignore_ascii_case(key)) {
                    out.push(blk.clone());
                } else {
                    walk(blk, key, out);
                }
            }
        }
    }
    let mut meshes: HashMap<String, ModelDef> = HashMap::new();
    let mut entities: Vec<(String, String, f32)> = Vec::new();
    if let Ok(dir) = std::fs::read_dir(game_dir.join("gfx/entities")) {
        for e in dir.flatten() {
            let path = e.path();
            let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            let Ok(text) = crate::pdx::read_text(&path) else { continue };
            let (root, _) = crate::pdx::parse(&text);
            let mut found = Vec::new();
            walk(&root, if ext == "asset" { "entity" } else { "pdxmesh" }, &mut found);
            for b in found {
                let Some(name) = b.get_str("name") else { continue };
                let scale = aoww_types::cast::f64_to_f32(b.get_f64("scale").unwrap_or(1.0));
                if ext == "asset" {
                    if let Some(m) = b.get_str("pdxmesh") {
                        entities.push((name.to_owned(), m.to_owned(), scale));
                    }
                } else if let Some(file) = b.get_str("file") {
                    let idle = b
                        .get_all("animation")
                        .filter_map(|v| v.as_block())
                        .find(|a| a.get_str("id") == Some("idle"))
                        .and_then(|a| a.get_str("type"))
                        .map(str::to_owned);
                    meshes.entry(name.to_owned()).or_insert(ModelDef { file: file.to_owned(), scale, idle });
                }
            }
        }
    }
    for (name, m, scale) in entities {
        if let Some(def) = meshes.get(&m).cloned() {
            meshes.entry(name).or_insert(ModelDef { scale: def.scale * scale, ..def });
        }
    }
    // Animation files, relative to the directory of the .asset naming them.
    let mut anims = HashMap::new();
    let mut stack = vec![game_dir.join("gfx/models")];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("asset")) {
                let Ok(text) = crate::pdx::read_text(&path) else { continue };
                let (root, _) = crate::pdx::parse(&text);
                let rel = dir.strip_prefix(game_dir).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                for a in root.get_all("animation").filter_map(|v| v.as_block()) {
                    if let (Some(n), Some(f)) = (a.get_str("name"), a.get_str("file")) {
                        anims.entry(n.to_owned()).or_insert(format!("{rel}/{f}"));
                    }
                }
            }
        }
    }
    (meshes, anims)
}

/// The infantry model each country's divisions show: `TAG_infantry_entity`
/// if the game has one, else the one for its graphical culture
/// (`common/countries/*.txt`), else the western European one.
pub fn infantry_models(game_dir: &Path, tags: &[String], set: &ObjectSet) -> Vec<String> {
    let mut culture_of: HashMap<String, String> = HashMap::new();
    if let Ok(dir) = std::fs::read_dir(game_dir.join("common/country_tags")) {
        for e in dir.flatten() {
            let Ok(text) = crate::pdx::read_text(&e.path()) else { continue };
            let (root, _) = crate::pdx::parse(&text);
            for item in &root.items {
                let (Some(tag), Some(file)) = (item.key, item.value.as_str()) else { continue };
                if let Ok(t) = crate::pdx::read_text(&game_dir.join("common").join(file))
                    && let Some(c) = crate::pdx::parse(&t).0.get_str("graphical_culture")
                {
                    culture_of.insert(tag.to_owned(), c.to_owned());
                }
            }
        }
    }
    let has = |n: &str| set.table.contains_key(n);
    tags.iter()
        .map(|tag| {
            let own = format!("{tag}_infantry_entity");
            if has(&own) {
                return own;
            }
            let by_culture = match culture_of.get(tag).map(String::as_str) {
                Some("eastern_european_gfx") => "generic_eastern_european_infantry_rifle_mesh".to_owned(),
                Some(c) => format!("{c}_infantry_entity"),
                None => String::new(),
            };
            if has(&by_culture) { by_culture } else { "generic_western_european_rifle_infantry_mesh".to_owned() }
        })
        .collect()
}

impl ObjectSet {
    /// Index and scale of a model, loading it (posed by its idle animation if
    /// it is skinned) and its textures the first time.
    pub fn model(&mut self, name: &str) -> Option<(usize, f32)> {
        if let Some(m) = self.model_of.get(name) {
            return *m;
        }
        let loaded = self.load_model(name);
        self.model_of.insert(name.to_owned(), loaded);
        loaded
    }

    fn load_model(&mut self, name: &str) -> Option<(usize, f32)> {
        let def = self.table.get(name)?.clone();
        let root = mesh::load(&self.game_dir.join(&def.file)).ok()?;
        let anim = def.idle.as_ref().and_then(|a| self.anims.get(a)).and_then(|f| mesh::load(&self.game_dir.join(f)).ok());
        let dir = Path::new(&def.file).parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        let mut parts = Vec::new();
        for p in mesh::posed_parts(&root, anim.as_ref()) {
            let Some(d) = &p.diffuse else { continue };
            let path = format!("{dir}/{d}");
            let texture = match self.tex_of.get(&path) {
                Some(&t) => t,
                None => {
                    let img = image::load(&self.game_dir, &path).unwrap_or_else(|_| {
                        let mut i = Image::new(1, 1);
                        i.rgba.copy_from_slice(&[150, 150, 140, 255]);
                        i
                    });
                    self.textures.push(img);
                    self.tex_of.insert(path, self.textures.len() - 1);
                    self.textures.len() - 1
                }
            };
            let base_vertex = aoww_types::cast::to_i32(self.vertices.len());
            let first_index = aoww_types::cast::to_u32(self.indices.len());
            for ((&pos, &normal), &uv) in p.positions.iter().zip(&p.normals).zip(&p.uvs) {
                self.vertices.push(ObjectVertex { pos, normal, uv });
            }
            self.indices.extend_from_slice(&p.indices);
            parts.push(Part { first_index, index_count: aoww_types::cast::to_u32(p.indices.len()), base_vertex, texture });
        }
        if parts.is_empty() {
            return None;
        }
        self.models.push(parts);
        self.model_names.push(name.to_owned());
        self.cells.push(vec![Vec::new(); self.cols * self.rows]);
        Some((self.models.len() - 1, def.scale))
    }

    fn place(&mut self, name: &str, x: f32, z: f32, rot: f32, jitter: f32) {
        let Some((m, scale)) = self.model(name) else { return };
        let (cx, cz) = (aoww_types::cast::f32_to_usize(x / CELL), aoww_types::cast::f32_to_usize(z / CELL));
        let cell = cz.min(self.rows - 1) * self.cols + cx.min(self.cols - 1);
        if let Some(slot) = self.cells.get_mut(m).and_then(|c| c.get_mut(cell)) {
            slot.push(ObjectInstance { pos: [x, z], rot, scale: scale * jitter });
            self.total += 1;
        }
    }

    /// `heightmap`: map-resolution height bytes; `colormap`: the colour map
    /// with its city mask in alpha.
    pub fn load(game_dir: &Path, (mw, mh): (usize, usize), heightmap: &[u8], colormap: &Image) -> ObjectSet {
        let (table, anims) = model_table(game_dir);
        let mut set = ObjectSet {
            vertices: Vec::new(),
            indices: Vec::new(),
            textures: Vec::new(),
            models: Vec::new(),
            model_names: Vec::new(),
            cols: aoww_types::cast::f32_to_usize((mw as f32 / CELL).ceil()),
            rows: aoww_types::cast::f32_to_usize((mh as f32 / CELL).ceil()),
            cells: Vec::new(),
            total: 0,
            game_dir: game_dir.to_owned(),
            table,
            anims,
            model_of: HashMap::new(),
            tex_of: HashMap::new(),
        };
        let dry = |x: f32, z: f32| {
            let (xi, zi) = (aoww_types::cast::f32_to_usize(x).min(mw - 1), aoww_types::cast::f32_to_usize(z).min(mh - 1));
            heightmap.get(zi * mw + xi).copied().unwrap_or(0) as f32 * 0.1 > 9.8
        };

        // Forests: trees.bmp palette index N -> mesh "mapobject_N".
        if let Ok(trees) = crate::assets::bmp::load(&game_dir.join("map/trees.bmp")) {
            use rayon::prelude::{IntoParallelIterator, ParallelIterator};
            let (sx, sz) = (mw as f32 / trees.width as f32, mh as f32 / trees.height as f32);
            let tree_rows: Vec<Vec<(u8, f32, f32, f32, f32)>> = (0..trees.height)
                .into_par_iter()
                .map(|ty| {
                    let mut row = Vec::new();
                    for tx in 0..trees.width {
                        let Some(&idx) = trees.data.get(ty * trees.width + tx) else { continue };
                        if idx == 0 {
                            continue;
                        }
                        let h = hash(aoww_types::cast::to_u32(tx), aoww_types::cast::to_u32(ty), 1);
                        let x = (tx as f32 + 0.2 + 0.6 * unit(h)) * sx;
                        let z = (ty as f32 + 0.2 + 0.6 * unit(h.rotate_left(11))) * sz;
                        if dry(x, z) {
                            let rot = unit(h.rotate_left(22)) * std::f32::consts::TAU;
                            row.push((idx, x, z, rot, 0.85 + 0.3 * unit(h.rotate_left(5))));
                        }
                    }
                    row
                })
                .collect();
            for row in tree_rows {
                for (idx, x, z, rot, jitter) in row {
                    set.place(&format!("mapobject_{idx}"), x, z, rot, jitter);
                }
            }
        }

        // Cities: the colour map's alpha marks urban land; cities.bmp picks the
        // style group; the building is chosen by distance to the urban edge.
        let groups = city_groups(game_dir);
        if let (Ok(styles), false) = (crate::assets::bmp::load(&game_dir.join("map/cities.bmp")), groups.is_empty()) {
            use rayon::prelude::{IndexedParallelIterator, IntoParallelIterator, ParallelIterator, ParallelSliceMut};
            const STEP: usize = 2;
            let (gw, gh) = (mw / STEP, mh / STEP);
            if gw > 0 && gh > 0 {
                let urban = |gx: usize, gy: usize| {
                    let cx = (gx * STEP * colormap.width as usize / mw).min(colormap.width as usize - 1);
                    let cy = (gy * STEP * colormap.height as usize / mh).min(colormap.height as usize - 1);
                    colormap.rgba.get((cy * colormap.width as usize + cx) * 4 + 3).copied().unwrap_or(0) > 90
                };
                // Chebyshev distance to non-urban land, capped at 4, by repeated erosion.
                let mut dist: Vec<u8> = vec![0; gw * gh];
                dist.par_chunks_mut(gw).enumerate().for_each(|(gy, row)| {
                    for (gx, cell) in row.iter_mut().enumerate() {
                        *cell = urban(gx, gy) as u8;
                    }
                });
                for d in 1..4u8 {
                    let prev = dist.clone();
                    dist.par_chunks_mut(gw).enumerate().for_each(|(gy, row)| {
                        if gy == 0 || gy + 1 >= gh {
                            return;
                        }
                        for gx in 1..gw.saturating_sub(1) {
                            let i = gy * gw + gx;
                            if prev.get(i).copied() == Some(d)
                                && [i - 1, i + 1, i - gw, i + gw, i - gw - 1, i - gw + 1, i + gw - 1, i + gw + 1]
                                    .iter()
                                    .all(|&j| prev.get(j).copied().is_some_and(|v| v >= d))
                                && let Some(cell) = row.get_mut(gx)
                            {
                                *cell = d + 1;
                            }
                        }
                    });
                }
                let city_rows: Vec<Vec<(&str, f32, f32, f32)>> = (0..gh)
                    .into_par_iter()
                    .map(|gy| {
                        let mut row = Vec::new();
                        for gx in 0..gw {
                            let d = dist.get(gy * gw + gx).copied().unwrap_or(0) as u32;
                            if d == 0 {
                                continue;
                            }
                            let (x, z) = ((gx * STEP) as f32 + 1.0, (gy * STEP) as f32 + 1.0);
                            let Some(&style) =
                                styles.data.get((gy * STEP).min(styles.height - 1) * styles.width + (gx * STEP).min(styles.width - 1))
                            else {
                                continue;
                            };
                            let Some((_, density, buildings)) = groups.iter().find(|g| g.0 == style) else { continue };
                            let h = hash(aoww_types::cast::to_u32(gx), aoww_types::cast::to_u32(gy), 2);
                            if unit(h) > density.clamp(0.02, 1.0) || !dry(x, z) {
                                continue;
                            }
                            let Some((_, meshes)) = buildings.iter().rev().find(|b| b.0 <= d).or(buildings.first()) else { continue };
                            let Some(name) = meshes.get(h as usize % meshes.len().max(1)) else { continue };
                            let rot = (h >> 3 & 3) as f32 * std::f32::consts::FRAC_PI_2;
                            row.push((name.as_str(), x, z, rot));
                        }
                        row
                    })
                    .collect();
                for row in city_rows {
                    for (name, x, z, rot) in row {
                        set.place(name, x, z, rot, 1.0);
                    }
                }
            }
        }
        set
    }

    /// Instances in the map rectangle `lo..hi` (x may run past the map edges,
    /// it wraps), grouped by model: (instances, per model (start, count)).
    /// `extra` are dynamic instances (model, instance), e.g. soldiers, added
    /// when inside the rectangle. `show` selects the baked layers.
    pub fn visible(
        &self,
        lo: (f32, f32),
        hi: (f32, f32),
        extra: &[(usize, ObjectInstance)],
        out: &mut Vec<ObjectInstance>,
        ranges: &mut Vec<(usize, u32, u32)>,
        show: &ObjectLayers,
    ) {
        out.clear();
        ranges.clear();
        let (c0, c1) = (aoww_types::cast::f32_to_i64((lo.0 / CELL).floor()), aoww_types::cast::f32_to_i64((hi.0 / CELL).floor()));
        let (r0, r1) = (
            aoww_types::cast::f32_to_i64((lo.1 / CELL).floor()).max(0),
            aoww_types::cast::f32_to_i64((hi.1 / CELL).floor()).min(aoww_types::cast::to_i64(self.rows) - 1),
        );
        let w = self.cols as f32 * CELL;
        let inside = |p: [f32; 2]| {
            let x = p[0] + ((((lo.0 + hi.0) / 2.0) - p[0]) / w).round() * w;
            x >= lo.0 && x <= hi.0 && p[1] >= lo.1 && p[1] <= hi.1
        };
        for (m, cells) in self.cells.iter().enumerate() {
            // The trees are the `mapobject_N` meshes; every other baked model
            // is a city building.
            let is_tree = self.model_names.get(m).is_some_and(|name| name.starts_with("mapobject_"));
            let baked = (is_tree && show.trees) || (!is_tree && show.buildings && show.cities);
            let start = aoww_types::cast::to_u32(out.len());
            if baked {
                for r in r0..=r1 {
                    for c in c0..=c1.min(c0 + aoww_types::cast::to_i64(self.cols) - 1) {
                        let cw = aoww_types::cast::to_usize(c.rem_euclid(aoww_types::cast::to_i64(self.cols)));
                        if let Some(cell_objs) = cells.get(aoww_types::cast::to_usize(r) * self.cols + cw) {
                            out.extend_from_slice(cell_objs);
                        }
                    }
                }
            }
            // Independent extra units are not city/building instances.
            out.extend(extra.iter().filter(|(em, i)| *em == m && inside(i.pos)).map(|(_, i)| *i));
            let n = aoww_types::cast::to_u32(out.len()) - start;
            if n > 0 {
                ranges.push((m, start, n));
            }
        }
    }
}

/// Which baked object layers the map draws (soldiers are extra instances).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectLayers {
    pub trees: bool,
    pub buildings: bool,
    pub cities: bool,
}

fn hash(a: u32, b: u32, salt: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// `map/cities.txt`: per colour index of `cities.bmp`, the density and the
/// meshes by distance to the edge of the urban area.
fn city_groups(game_dir: &Path) -> Vec<(u8, f32, Vec<(u32, Vec<String>)>)> {
    let Ok(text) = crate::pdx::read_text(&game_dir.join("map/cities.txt")) else { return Vec::new() };
    let (root, _) = crate::pdx::parse(&text);
    root.get_all("city_group")
        .filter_map(|v| v.as_block())
        .filter_map(|g| {
            let color = u8::try_from(g.get_i64("color_index")?).ok()?;
            let density = aoww_types::cast::f64_to_f32(g.get_f64("density").unwrap_or(0.5));
            let mut buildings: Vec<(u32, Vec<String>)> = g
                .get_all("building")
                .filter_map(|v| v.as_block())
                .map(|b| {
                    let d = aoww_types::cast::to_u32(b.get_i64("distance").unwrap_or(1).max(0));
                    let meshes =
                        b.get_block("mesh").map(|m| m.values().filter_map(|v| v.as_str()).map(str::to_owned).collect()).unwrap_or_default();
                    (d, meshes)
                })
                .collect();
            buildings.sort_by_key(|b| b.0);
            Some((color, density, buildings))
        })
        .collect()
}

#[cfg(test)]
#[path = "objects_graphics_layers_tests.rs"]
mod graphics_layers_tests;
