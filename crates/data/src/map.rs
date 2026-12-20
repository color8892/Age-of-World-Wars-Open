//! Pure province map data model and geometry/building lookups.

/// Kilometres per map pixel (NGame.MAP_SCALE_PIXEL_TO_KM in 00_defines.lua).
pub const KM_PER_PIXEL: f64 = 7.114;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProvKind {
    Land,
    Sea,
    Lake,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct ProvinceDef {
    pub rgb: [u8; 3],
    pub kind: ProvKind,
    pub coastal: bool,
    pub terrain: String,
    pub continent: u16,
}

#[derive(Clone)]
pub struct MapData {
    pub sea_passages: std::collections::BTreeMap<(u32, u32), crate::sea_passage::Passage>,
    pub width: usize,
    pub height: usize,
    /// Indexed by province id. Id 0 is the "no province" placeholder.
    pub defs: Vec<ProvinceDef>,
    /// Province id for every pixel, row-major, top row first.
    pub pixels: Vec<u16>,
    /// Adjacency graph in CSR form: neighbours of `p` are `adj[adj_start[p]..adj_start[p+1]]`.
    pub adj_start: Vec<u32>,
    pub adj: Vec<u32>,
    /// Distance in metres along each CSR edge (centroid to centroid).
    pub adj_len_m: Vec<u32>,
    pub centroid: Vec<(f32, f32)>,
    pub pixel_count: Vec<u32>,
    /// 1936 railways (`map/railways.txt`).
    pub railways: Vec<Railway>,
    /// Supply hubs (`map/supply_nodes.txt`): (level, province).
    pub supply_nodes: Vec<(u8, u32)>,
    /// Where each province's supply hub / railway station sits (map pixels).
    pub node_pos: Vec<(f32, f32)>,
    /// State-id keyed physical airports from `map/buildings.txt` (top-origin pixels).
    pub air_bases: std::collections::BTreeMap<u32, AirBaseLocation>,
    /// Native `rocket_site_spawn` coordinates; actual working levels are dynamic.
    pub rocket_sites: std::collections::BTreeMap<u32, AirBaseLocation>,
    pub building_spawn_points: std::collections::BTreeMap<String, std::collections::BTreeMap<u32, Vec<AirBaseLocation>>>,
    /// Railway graph in CSR form (neighbours along a railway line).
    pub rail_start: Vec<u32>,
    pub rail_adj: Vec<u32>,
    /// Railway level 1..=5 along each CSR rail edge.
    pub rail_level: Vec<u8>,
    /// Engine rule (docs/land.md#river-crossing): bordering province pairs
    /// `(a, b)` with `a < b` whose shared border pixels carry river colour,
    /// with the highest river palette index found there. Sorted. Read-only:
    /// [`MapData::set_river_edges`] replaces it together with its CSR lookup.
    pub river_edges: RiverEdges,
}

/// River borders plus a lookup aligned with the adjacency CSR. The fields are
/// private so both only change together, through [`MapData::set_river_edges`]
/// or [`MapData::rebuild_river_lookup`]; reads go through `Deref` to the slice.
#[derive(Clone, Default)]
pub struct RiverEdges {
    /// `(a, b, index)` with `a < b`, sorted by `(a, b)`.
    edges: Vec<(u32, u32, u8)>,
    /// `by_adj[i] == river_index(p, adj[i])` for every CSR slot `i` of province
    /// `p`; empty when `edges` is. `Option` rather than a sentinel, so every
    /// `u8` palette index (tests set arbitrary ones) stays representable.
    by_adj: Vec<Option<u8>>,
}

impl RiverEdges {
    pub fn as_slice(&self) -> &[(u32, u32, u8)] {
        &self.edges
    }
}

impl std::ops::Deref for RiverEdges {
    type Target = [(u32, u32, u8)];
    fn deref(&self) -> &[(u32, u32, u8)] {
        &self.edges
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirBaseLocation {
    pub province: u32,
    pub position: (f32, f32),
}

#[derive(Debug, Clone)]
pub struct Railway {
    pub level: u8,
    /// Consecutive provinces along the line.
    pub provinces: Vec<u32>,
}

impl MapData {
    /// Highest river palette index on the border of `a` and `b`, if any.
    pub fn river_index(&self, a: u32, b: u32) -> Option<u8> {
        let key = (a.min(b), a.max(b));
        self.river_edges.binary_search_by_key(&key, |&(x, y, _)| (x, y)).ok().and_then(|i| self.river_edges.get(i).map(|e| e.2))
    }
    pub fn num_provinces(&self) -> usize {
        self.defs.len()
    }
    pub fn neighbors(&self, p: usize) -> &[u32] {
        let (Some(&start), Some(&end)) = (self.adj_start.get(p), self.adj_start.get(p + 1)) else {
            return &[];
        };
        self.adj.get(start as usize..end as usize).unwrap_or(&[])
    }
    /// `neighbors(p)` paired with `river_index(p, q)` for each neighbour `q`,
    /// read from the CSR-aligned lookup instead of a binary search. Debug
    /// builds check every pair against `river_index`, so a stale lookup fails.
    pub fn neighbors_with_river(&self, p: usize) -> impl Iterator<Item = (u32, Option<u8>)> + '_ {
        let neighbours = self.neighbors(p);
        let start = self.adj_start.get(p).map_or(0, |&s| s as usize);
        let rivers: &[Option<u8>] = self.river_edges.by_adj.get(start..start + neighbours.len()).unwrap_or_default();
        neighbours.iter().enumerate().map(move |(i, &q)| {
            let river = rivers.get(i).copied().flatten();
            debug_assert_eq!(
                river,
                self.river_index(aoww_types::cast::to_u32(p), q),
                "stale river lookup: call MapData::rebuild_river_lookup after editing adj_start/adj"
            );
            (q, river)
        })
    }
    /// Replaces the river borders (sorted by `(a, b)` with `a < b`, as
    /// `river_index` requires) and rebuilds the CSR-aligned lookup.
    pub fn set_river_edges(&mut self, edges: Vec<(u32, u32, u8)>) {
        self.river_edges.edges = edges;
        self.rebuild_river_lookup();
    }
    /// Rebuilds the CSR-aligned river lookup from `river_edges`, `adj_start`
    /// and `adj`; call it after editing the adjacency of a map with rivers.
    pub fn rebuild_river_lookup(&mut self) {
        self.river_edges.by_adj = self.river_lookup();
    }
    /// `river_index(p, adj[i])` for every CSR slot `i`, in slot order; empty
    /// without river borders.
    fn river_lookup(&self) -> Vec<Option<u8>> {
        if self.river_edges.edges.is_empty() {
            return Vec::new();
        }
        let by_adj: Vec<Option<u8>> = (0u32..)
            .zip(self.adj_start.iter().zip(self.adj_start.iter().skip(1)))
            .flat_map(|(p, (&s, &e))| self.adj.get(s as usize..e as usize).unwrap_or_default().iter().map(move |&q| self.river_index(p, q)))
            .collect();
        debug_assert_eq!(by_adj.len(), self.adj.len(), "the adjacency CSR must cover adj exactly");
        by_adj
    }
    /// Model positions can fall just over a province border. Keep their actual
    /// coordinates, choosing the nearest province of the declared state in that case.
    /// Maps without a placement use their state's capital as a documented fallback.
    pub fn air_base_in_state(&self, state: u32, provinces: &[u32], capital: u32) -> Option<AirBaseLocation> {
        self.building_in_state(&self.air_bases, state, provinces, capital)
    }
    pub fn rocket_site_in_state(&self, state: u32, provinces: &[u32], capital: u32) -> Option<AirBaseLocation> {
        self.building_in_state(&self.rocket_sites, state, provinces, capital)
    }
    fn building_in_state(
        &self,
        placements: &std::collections::BTreeMap<u32, AirBaseLocation>,
        state: u32,
        provinces: &[u32],
        capital: u32,
    ) -> Option<AirBaseLocation> {
        let Some(&base) = placements.get(&state) else {
            return self.centroid.get(capital as usize).map(|&position| AirBaseLocation { province: capital, position });
        };
        if provinces.contains(&base.province) && self.defs.get(base.province as usize).is_some_and(|p| p.kind == ProvKind::Land) {
            return Some(base);
        }
        let width = self.width.max(1) as f64;
        provinces
            .iter()
            .filter(|&&province| self.defs.get(province as usize).is_some_and(|p| p.kind == ProvKind::Land))
            .filter_map(|&province| {
                self.centroid.get(province as usize).map(|&position| {
                    let dx = (position.0 as f64 - base.position.0 as f64).abs().rem_euclid(width);
                    (province, dx.min(width - dx).hypot(position.1 as f64 - base.position.1 as f64))
                })
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map(|(province, _)| AirBaseLocation { province, ..base })
    }
}

/// Pixel-array layout of an uncompressed BMP whose 54-byte header and `BM`
/// magic the caller has already checked.
pub struct BmpLayout {
    pub offset: usize,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub bottom_up: bool,
}

/// Validates the header's offset and size before any pixel access: an empty
/// or negative width, a zero height, size arithmetic that overflows or a
/// pixel array running past the file is rejected instead of panicking.
pub fn bmp_layout(f: &[u8], bytes_per_pixel: usize) -> Result<BmpLayout, &'static str> {
    let rd32 = |o: usize| -> Result<i32, &'static str> {
        let arr: [u8; 4] = f.get(o..o + 4).ok_or("truncated")?.try_into().map_err(|_| "truncated")?;
        Ok(i32::from_le_bytes(arr))
    };
    let (offset, raw_w, raw_h) = (rd32(10)?, rd32(18)?, rd32(22)?);
    if offset < 0 || raw_w <= 0 || raw_h == 0 {
        return Err("invalid size");
    }
    let (offset, width, height) =
        (aoww_types::cast::to_usize(offset), aoww_types::cast::to_usize(raw_w), aoww_types::cast::to_usize(raw_h.unsigned_abs()));
    let stride = width.checked_mul(bytes_per_pixel).and_then(|row| row.checked_add(3)).ok_or("invalid size")? & !3;
    let end = stride.checked_mul(height).and_then(|size| size.checked_add(offset)).ok_or("invalid size")?;
    if f.len() < end {
        return Err("truncated");
    }
    Ok(BmpLayout { offset, width, height, stride, bottom_up: raw_h > 0 })
}

#[cfg(test)]
#[path = "map_bmp_layout_tests.rs"]
mod bmp_layout_tests;
