//! Live political passage checks and explicit invasion sea control.
use crate::NavalAirHost;
use crate::air_navy::navy_ops::fleet_sea_balance_points;
use crate::naval_navigation::naval_order_zone;
use aoww_data::map::{MapData, ProvKind};
use aoww_data::sea_passage::Passage;
use aoww_logistics::shipments::SeaRoute;
use aoww_script::Script;
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use aoww_world::types::NavalMission;
use std::collections::HashMap;

type ZoneFleetPoints = std::sync::Arc<Vec<Vec<(u16, u64)>>>;

/// Fleet points and blockade states for one immutable world. A funding
/// pass and an AI route comparison each get their own independent index.
#[derive(Default)]
pub struct SeaBalanceMemo {
    /// Per-owner war state: 0 = uncached, 1 = peaceful, 2 = at war with an alive country.
    owner_at_war: Vec<u8>,
    /// Flat `(owner, zone)` cache: 0 = uncached, 1 = clear, 2 = blockaded.
    blockaded: Vec<u8>,
    stride: usize,
    fallback: HashMap<(u16, u16), bool>,
    /// Lazily populated active fleet points grouped by sea zone: `zone_owner_points[z]` holds `(fleet_owner, points)`.
    zone_owner_points: Option<ZoneFleetPoints>,
}
impl SeaBalanceMemo {
    #[inline]
    fn is_owner_at_war(&mut self, world: &World, owner: CountryId) -> bool {
        let o = owner.index();
        let n_countries = world.st.n_countries;
        if o >= n_countries {
            return owner != NONE;
        }
        if self.owner_at_war.len() < n_countries {
            self.owner_at_war.resize(n_countries, 0);
        }
        let state = self.owner_at_war.get(o).copied().unwrap_or(0);
        if state != 0 {
            return state == 2;
        }
        let at_war = (0..aoww_types::cast::to_u16(n_countries))
            .any(|c| world.alive.get(c as usize).copied().unwrap_or(false) && world.wars.at_war(owner.raw(), c));
        if let Some(slot) = self.owner_at_war.get_mut(o) {
            *slot = if at_war { 2 } else { 1 };
        }
        at_war
    }

    fn zone_fleets(&mut self, world: &World, host: &dyn NavalAirHost) -> &ZoneFleetPoints {
        self.zone_owner_points.get_or_insert_with(|| {
            let num_zones = world.st.num_sea_zones;
            let mut points_by_zone: Vec<Vec<(u16, u64)>> = vec![Vec::new(); num_zones];
            for f in &world.naval.fleet_registry.fleets {
                if f.mission == NavalMission::Hold {
                    continue;
                }
                let Some(z) = naval_order_zone(world, f) else {
                    continue;
                };
                let z_idx = z as usize;
                if z_idx >= num_zones {
                    continue;
                }
                let c = f.owner;
                if !world.alive.get(c as usize).copied().unwrap_or(false) {
                    continue;
                }
                let points = fleet_sea_balance_points(world, host, f, z);
                if points == 0 {
                    continue;
                }
                if let Some(bucket) = points_by_zone.get_mut(z_idx) {
                    if let Some(entry) = bucket.iter_mut().find(|(owner, _)| *owner == c) {
                        entry.1 += points;
                    } else {
                        bucket.push((c, points));
                    }
                }
            }
            std::sync::Arc::new(points_by_zone)
        })
    }

    /// Workers see the same read-only fleet snapshot. The per-owner
    /// diplomacy and blockade maps remain local to their own batch.
    pub(crate) fn worker(&mut self, world: &World, host: &dyn NavalAirHost) -> Self {
        Self { zone_owner_points: Some(self.zone_fleets(world, host).clone()), ..Self::default() }
    }

    fn naval_balance_indexed(&mut self, world: &World, host: &dyn NavalAirHost, owner: CountryId, z: u16) -> (u64, u64) {
        let Some(bucket) = self.zone_fleets(world, host).get(z as usize) else {
            return (0, 0);
        };
        let (mut friendly, mut hostile) = (0u64, 0u64);
        for &(c, points) in bucket {
            if world.wars.at_war(owner.raw(), c) {
                hostile += points;
            } else if c == owner.raw() || host.is_ally(world, owner, CountryId(c)) {
                friendly += points;
            }
        }
        (friendly, hostile)
    }

    #[inline]
    fn is_blockaded(&mut self, world: &World, host: &dyn NavalAirHost, owner: CountryId, zone: u16) -> bool {
        let n_countries = world.st.n_countries;
        let num_sea_zones = world.st.num_sea_zones;
        let o = owner.index();
        let z = zone as usize;
        if o < n_countries && z < num_sea_zones {
            if self.stride != num_sea_zones || self.blockaded.len() < n_countries * num_sea_zones {
                self.stride = num_sea_zones;
                self.blockaded.clear();
                self.blockaded.resize(n_countries * num_sea_zones, 0);
            }
            let idx = o * self.stride + z;
            let state = self.blockaded.get(idx).copied().unwrap_or(0);
            if state != 0 {
                return state == 2;
            }
            let (friendly, hostile) = self.naval_balance_indexed(world, host, owner, zone);
            let blk = hostile > 0 && hostile > friendly;
            if let Some(slot) = self.blockaded.get_mut(idx) {
                *slot = if blk { 2 } else { 1 };
            }
            return blk;
        }
        if let Some(&blk) = self.fallback.get(&(owner.raw(), zone)) {
            return blk;
        }
        let (friendly, hostile) = self.naval_balance_indexed(world, host, owner, zone);
        let blk = hostile > 0 && hostile > friendly;
        self.fallback.insert((owner.raw(), zone), blk);
        blk
    }
}

const CAT_CONTESTED: u8 = 0;
const CAT_ENEMY: u8 = 1;
const CAT_FRIEND: u8 = 2;
const CAT_NEUTRAL: u8 = 3;

#[derive(Clone)]
struct ParsedPassage {
    always_closed: bool,
    disabled: Option<Script>,
    required_provinces: Vec<usize>,
    is_enemy: Option<Script>,
    is_friend: Option<Script>,
    is_neutral: Option<Script>,
    trade_mask: u8,
    army_mask: u8,
}

impl ParsedPassage {
    fn from_passage(passage: &Passage) -> Self {
        let Some(rule) = &passage.rule else {
            return Self::closed();
        };
        let disabled = rule.get("is_disabled").and_then(|x| x.as_block()).map(|b| {
            if b.items.iter().any(|i| matches!(i.key.as_deref(), Some("tooltip" | "custom_effect_tooltip"))) {
                let mut stripped = b.clone();
                stripped.items.retain(|i| !matches!(i.key.as_deref(), Some("tooltip" | "custom_effect_tooltip")));
                stripped
            } else {
                b.clone()
            }
        });
        let Some(required) = rule.get("required_provinces").and_then(|x| x.as_block()) else {
            return Self::closed();
        };
        let mut required_provinces = Vec::new();
        for value in required.values() {
            let Some(p) = value.as_str().and_then(|s| s.parse::<usize>().ok()) else {
                return Self::closed();
            };
            required_provinces.push(p);
        }
        if required_provinces.is_empty() {
            return Self::closed();
        }
        let mut trade_mask = 0u8;
        let mut army_mask = 0u8;
        for (name, bit) in [("contested", CAT_CONTESTED), ("enemy", CAT_ENEMY), ("friend", CAT_FRIEND), ("neutral", CAT_NEUTRAL)] {
            if let Some(block) = rule.get(name).and_then(|x| x.as_block()) {
                if block.get_str("trade") == Some("yes") {
                    trade_mask |= 1 << bit;
                }
                if block.get_str("army") == Some("yes") {
                    army_mask |= 1 << bit;
                }
            }
        }
        Self {
            always_closed: false,
            disabled,
            required_provinces,
            is_enemy: rule.get("is_enemy").and_then(|x| x.as_block()).cloned(),
            is_friend: rule.get("is_friend").and_then(|x| x.as_block()).cloned(),
            is_neutral: rule.get("is_neutral").and_then(|x| x.as_block()).cloned(),
            trade_mask,
            army_mask,
        }
    }

    fn closed() -> Self {
        Self {
            always_closed: true,
            disabled: None,
            required_provinces: Vec::new(),
            is_enemy: None,
            is_friend: None,
            is_neutral: None,
            trade_mask: 0,
            army_mask: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct MapIdentity {
    map_ptr: usize,
    sim_digest_hash: u64,
    defs_len: usize,
    adj_len: usize,
    passages_len: usize,
    small_map_hash: u64,
}

impl MapIdentity {
    #[inline]
    fn of(world: &World) -> Self {
        let map = &world.st.map;
        let sim_digest = &world.st.data_fingerprint.simulation_digest;
        let sim_digest_hash = if sim_digest.is_empty() {
            0
        } else {
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for &b in sim_digest.as_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
            }
            h | 1
        };
        let small_map_hash = if sim_digest_hash == 0 && map.adj_len_m.len() <= 4096 {
            let mut h = 0x517c_c1b7_2722_0a95u64;
            for def in &map.defs {
                let tag = ((def.kind as u64) << 1) | u64::from(def.coastal);
                h = (h.rotate_left(5) ^ tag).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            for &s in &map.adj_start {
                h = (h.rotate_left(5) ^ u64::from(s)).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            for &a in &map.adj {
                h = (h.rotate_left(5) ^ u64::from(a)).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            for &l in &map.adj_len_m {
                h = (h.rotate_left(5) ^ u64::from(l)).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            for &(a, b) in map.sea_passages.keys() {
                h = (h.rotate_left(5) ^ u64::from(a)).wrapping_mul(0x517c_c1b7_2722_0a95);
                h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
            }
            h
        } else {
            0
        };
        Self {
            map_ptr: std::sync::Arc::as_ptr(map) as usize,
            sim_digest_hash,
            defs_len: map.defs.len(),
            adj_len: map.adj.len(),
            passages_len: map.sea_passages.len(),
            small_map_hash,
        }
    }
}

const ROUTE_CACHE_BUCKETS: usize = 2048;

#[derive(Default)]
struct RouteCacheSlot {
    /// 0 = empty, 1 = invalid route, 2 = valid route.
    state: u8,
    hash: u64,
    distance_m: u64,
    provinces: Vec<u32>,
    passage_edges: Vec<(u32, u32)>,
}

#[derive(Default)]
struct RouteGeometryCache {
    identity: MapIdentity,
    slots: Vec<RouteCacheSlot>,
    bucket_mru: Vec<u8>,
    seen_stamp: Vec<u32>,
    stamp: u32,
    all_passages_prov_mask: Vec<u64>,
}

#[inline]
fn hash_sea_route(route: &SeaRoute) -> u64 {
    let mut h = route.distance_m ^ (route.provinces.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for &p in &route.provinces {
        h = (h.rotate_left(7) ^ u64::from(p)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    h ^ (h >> 32)
}

impl RouteGeometryCache {
    fn ensure_map(&mut self, world: &World) {
        let id = MapIdentity::of(world);
        if self.identity == id && !self.slots.is_empty() {
            return;
        }
        self.identity = id;
        if self.slots.is_empty() {
            self.slots.resize_with(ROUTE_CACHE_BUCKETS * 2, RouteCacheSlot::default);
            self.bucket_mru.resize(ROUTE_CACHE_BUCKETS, 0);
        } else {
            for slot in &mut self.slots {
                slot.state = 0;
            }
        }
        let map = &world.st.map;
        let n_provs = map.defs.len();
        if self.seen_stamp.len() < n_provs {
            self.seen_stamp.resize(n_provs, 0);
        }
        if map.sea_passages.is_empty() {
            self.all_passages_prov_mask.clear();
        } else {
            let mask_len = n_provs.div_ceil(64);
            self.all_passages_prov_mask.resize(mask_len, 0);
            self.all_passages_prov_mask.fill(0);
            for &(a, b) in map.sea_passages.keys() {
                let a_idx = a as usize;
                let b_idx = b as usize;
                if a_idx < n_provs
                    && let Some(word) = self.all_passages_prov_mask.get_mut(a_idx >> 6)
                {
                    *word |= 1u64 << (a_idx & 63);
                }
                if b_idx < n_provs
                    && let Some(word) = self.all_passages_prov_mask.get_mut(b_idx >> 6)
                {
                    *word |= 1u64 << (b_idx & 63);
                }
            }
        }
    }

    fn validate_into(&mut self, map: &MapData, route: &SeaRoute, passages_out: &mut Vec<(u32, u32)>) -> bool {
        passages_out.clear();
        let len = route.provinces.len();
        if len < 3 || len > map.defs.len() {
            return false;
        }
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.seen_stamp.fill(0);
            self.stamp = 1;
        }
        let stamp = self.stamp;
        let mut total = 0u64;
        let has_passages = !self.all_passages_prov_mask.is_empty();
        for (i, &p) in route.provinces.iter().enumerate() {
            let idx = p as usize;
            let Some(def) = map.defs.get(idx) else {
                passages_out.clear();
                return false;
            };
            if self.seen_stamp.get(idx).copied() == Some(stamp) {
                passages_out.clear();
                return false;
            }
            if let Some(s) = self.seen_stamp.get_mut(idx) {
                *s = stamp;
            }
            if i == 0 || i + 1 == len {
                if def.kind != ProvKind::Land || !def.coastal {
                    passages_out.clear();
                    return false;
                }
            } else if def.kind != ProvKind::Sea {
                passages_out.clear();
                return false;
            }
            if let Some(&next) = route.provinces.get(i + 1) {
                let Some(offset) = map.neighbors(idx).iter().position(|&n| n == next) else {
                    passages_out.clear();
                    return false;
                };
                let start = map.adj_start.get(idx).copied().unwrap_or(0) as usize;
                total += aoww_types::cast::to_u64(map.adj_len_m.get(start + offset).copied().unwrap_or(1).max(1));
                if has_passages {
                    let next_idx = next as usize;
                    if next_idx < map.defs.len()
                        && self.all_passages_prov_mask.get(idx >> 6).is_some_and(|w| ((w >> (idx & 63)) & 1) != 0)
                        && self.all_passages_prov_mask.get(next_idx >> 6).is_some_and(|w| ((w >> (next_idx & 63)) & 1) != 0)
                    {
                        let key = (p.min(next), p.max(next));
                        if map.sea_passages.contains_key(&key) {
                            passages_out.push(key);
                        }
                    }
                }
            }
        }
        if total != route.distance_m {
            passages_out.clear();
            return false;
        }
        true
    }

    fn lookup(
        &mut self,
        world: &World,
        route: &SeaRoute,
        stack_edges: &mut [(u32, u32); 8],
        stack_len: &mut usize,
        overflow_edges: &mut Vec<(u32, u32)>,
    ) -> bool {
        *stack_len = 0;
        overflow_edges.clear();
        let map = &world.st.map;
        let len = route.provinces.len();
        if len < 3 || len > map.defs.len() {
            return false;
        }
        self.ensure_map(world);
        let hash = hash_sea_route(route);
        let bucket = aoww_types::cast::to_usize(hash & (ROUTE_CACHE_BUCKETS as u64 - 1));
        let base = bucket * 2;
        for way in 0..2 {
            let Some(slot) = self.slots.get(base + way) else {
                continue;
            };
            if slot.state != 0
                && slot.hash == hash
                && slot.distance_m == route.distance_m
                && slot.provinces.as_slice() == route.provinces.as_slice()
            {
                if let Some(mru) = self.bucket_mru.get_mut(bucket) {
                    *mru = aoww_types::cast::to_u8(way);
                }
                if slot.state == 1 {
                    return false;
                }
                let n = slot.passage_edges.len();
                if n <= 8 {
                    if let Some(dst) = stack_edges.get_mut(..n) {
                        dst.copy_from_slice(&slot.passage_edges);
                    }
                    *stack_len = n;
                } else {
                    overflow_edges.extend_from_slice(&slot.passage_edges);
                }
                return true;
            }
        }
        let victim_way = usize::from(self.bucket_mru.get(bucket).copied().unwrap_or(0) ^ 1);
        if let Some(mru) = self.bucket_mru.get_mut(bucket) {
            *mru = aoww_types::cast::to_u8(victim_way);
        }
        let slot_idx = base + victim_way;
        // Take scratch vector temporarily via swap to validate without extra allocations.
        let mut temp_passages = self.slots.get_mut(slot_idx).map_or_else(Vec::new, |s| std::mem::take(&mut s.passage_edges));
        let valid = self.validate_into(map, route, &mut temp_passages);
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return false;
        };
        slot.state = if valid { 2 } else { 1 };
        slot.hash = hash;
        slot.distance_m = route.distance_m;
        slot.provinces.clear();
        slot.provinces.extend_from_slice(&route.provinces);
        slot.passage_edges = temp_passages;
        if !valid {
            return false;
        }
        let n = slot.passage_edges.len();
        if n <= 8 {
            if let Some(dst) = stack_edges.get_mut(..n) {
                dst.copy_from_slice(&slot.passage_edges);
            }
            *stack_len = n;
        } else {
            overflow_edges.extend_from_slice(&slot.passage_edges);
        }
        true
    }
}

#[derive(Default)]
struct ParsedPassagesCache {
    map_ptr: usize,
    sim_digest_hash: u64,
    passages_len: usize,
    entries: HashMap<(u32, u32), std::sync::Arc<ParsedPassage>>,
}

thread_local! {
    static ROUTE_GEO_CACHE: std::cell::RefCell<RouteGeometryCache> = std::cell::RefCell::new(RouteGeometryCache::default());
    static PARSED_PASSAGES_CACHE: std::cell::RefCell<ParsedPassagesCache> = std::cell::RefCell::new(ParsedPassagesCache::default());
}

fn lookup_route_geometry(
    world: &World,
    route: &SeaRoute,
    stack_edges: &mut [(u32, u32); 8],
    stack_len: &mut usize,
    overflow_edges: &mut Vec<(u32, u32)>,
) -> bool {
    ROUTE_GEO_CACHE.with(|cell| cell.borrow_mut().lookup(world, route, stack_edges, stack_len, overflow_edges))
}

fn cached_parsed_passage(world: &World, key: (u32, u32), passage: &Passage) -> Option<std::sync::Arc<ParsedPassage>> {
    let sim_digest = &world.st.data_fingerprint.simulation_digest;
    if sim_digest.is_empty() {
        return None;
    }
    let mut sim_digest_hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in sim_digest.as_bytes() {
        sim_digest_hash = (sim_digest_hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    sim_digest_hash |= 1;
    let map_ptr = std::sync::Arc::as_ptr(&world.st.map) as usize;
    let passages_len = world.st.map.sea_passages.len();
    Some(PARSED_PASSAGES_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.map_ptr != map_ptr || cache.sim_digest_hash != sim_digest_hash || cache.passages_len != passages_len {
            cache.map_ptr = map_ptr;
            cache.sim_digest_hash = sim_digest_hash;
            cache.passages_len = passages_len;
            cache.entries.clear();
        }
        std::sync::Arc::clone(cache.entries.entry(key).or_insert_with(|| std::sync::Arc::new(ParsedPassage::from_passage(passage))))
    }))
}

/// Reusable scratch state for validating sea routes and checking per-owner
/// canal/strait passages across many shipments without per-route allocations.
pub struct SeaRouteChecker {
    current_owner: u16,
    owner_passages: Vec<((u32, u32), bool)>,
    local_parsed: Vec<((u32, u32), ParsedPassage)>,
    overflow_edges: Vec<(u32, u32)>,
}

impl SeaRouteChecker {
    pub fn new(_world: &World) -> Self {
        Self { current_owner: NONE, owner_passages: Vec::new(), local_parsed: Vec::new(), overflow_edges: Vec::new() }
    }

    pub fn prepare_owner(&mut self, _world: &World, owner: CountryId) {
        if self.current_owner != owner {
            self.current_owner = owner.raw();
            self.owner_passages.clear();
        }
    }

    #[inline]
    fn edge_allowed_for_owner(&mut self, world: &World, host: &dyn NavalAirHost, key: (u32, u32)) -> bool {
        if let Some(&(_, allowed)) = self.owner_passages.iter().find(|&&(k, _)| k == key) {
            return allowed;
        }
        let owner = self.current_owner;
        let allowed = if let Some(passage) = world.st.map.sea_passages.get(&key) {
            if let Some(parsed) = cached_parsed_passage(world, key, passage) {
                eval_parsed_passage(world, host, CountryId(owner), &parsed, false)
            } else {
                let idx = if let Some(pos) = self.local_parsed.iter().position(|(k, _)| *k == key) {
                    pos
                } else {
                    self.local_parsed.push((key, ParsedPassage::from_passage(passage)));
                    self.local_parsed.len() - 1
                };
                self.local_parsed.get(idx).is_some_and(|(_, p)| eval_parsed_passage(world, host, CountryId(owner), p, false))
            }
        } else {
            true
        };
        self.owner_passages.push((key, allowed));
        allowed
    }

    pub fn convoy_route_open(&mut self, world: &World, host: &dyn NavalAirHost, route: &SeaRoute) -> bool {
        let _t = host.hot_profile_named("route open: sea_route::valid");
        let mut stack_edges = [(0u32, 0u32); 8];
        let mut stack_len = 0usize;
        let valid = lookup_route_geometry(world, route, &mut stack_edges, &mut stack_len, &mut self.overflow_edges);
        drop(_t);
        if !valid {
            return false;
        }
        let _t = host.hot_profile_named("route open: edges allowed");
        let open = if stack_len == 0 && self.overflow_edges.is_empty() {
            true
        } else if self.overflow_edges.is_empty() {
            let mut ok = true;
            for &key in stack_edges.get(..stack_len).unwrap_or(&[]) {
                if !self.edge_allowed_for_owner(world, host, key) {
                    ok = false;
                    break;
                }
            }
            ok
        } else {
            let edges = std::mem::take(&mut self.overflow_edges);
            let mut ok = true;
            for &key in &edges {
                if !self.edge_allowed_for_owner(world, host, key) {
                    ok = false;
                    break;
                }
            }
            self.overflow_edges = edges;
            ok
        };
        drop(_t);
        open
    }
}

fn eval_passage_controls(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    controls: &[u16],
    is_enemy: Option<&Script>,
    is_friend: Option<&Script>,
    is_neutral: Option<&Script>,
) -> Option<u8> {
    let contested = controls.iter().any(|&a| controls.iter().any(|&b| world.wars.at_war(a, b)));
    if contested {
        return Some(CAT_CONTESTED);
    }
    let mut category = if controls.iter().any(|&c| world.wars.at_war(owner.raw(), c)) {
        CAT_ENEMY
    } else if controls.iter().any(|&c| {
        c == owner.raw() || host.is_ally(world, owner, CountryId(c)) || world.diplomacy.military_access.contains(&(c, owner.raw()))
    }) {
        CAT_FRIEND
    } else {
        CAT_NEUTRAL
    };
    const REJ_ENEMY: u8 = 1;
    const REJ_FRIEND: u8 = 2;
    const REJ_NEUTRAL: u8 = 4;
    let mut rejected = 0u8;
    for (trigger, kind, bit) in
        [(is_enemy, CAT_ENEMY, REJ_ENEMY), (is_friend, CAT_FRIEND, REJ_FRIEND), (is_neutral, CAT_NEUTRAL, REJ_NEUTRAL)]
    {
        // Installed map rules explicitly short-circuit neutral here.
        if bit == REJ_NEUTRAL && (rejected & (REJ_ENEMY | REJ_FRIEND)) == (REJ_ENEMY | REJ_FRIEND) {
            category = CAT_NEUTRAL;
            break;
        }
        if let Some(test) = trigger {
            match host.script_trigger(world, test, owner) {
                Some(true) => {
                    category = kind;
                    break;
                }
                Some(false) => {
                    rejected |= bit;
                }
                None => return None,
            }
        }
    }
    let cat_bit = |k: u8| match k {
        CAT_ENEMY => REJ_ENEMY,
        CAT_FRIEND => REJ_FRIEND,
        CAT_NEUTRAL => REJ_NEUTRAL,
        _ => 0,
    };
    if (rejected & cat_bit(category)) != 0 {
        category = if category == CAT_NEUTRAL { CAT_ENEMY } else { CAT_NEUTRAL };
        if (rejected & cat_bit(category)) != 0 {
            category = [(CAT_ENEMY, REJ_ENEMY), (CAT_FRIEND, REJ_FRIEND), (CAT_NEUTRAL, REJ_NEUTRAL)]
                .into_iter()
                .find(|&(_, b)| (rejected & b) == 0)
                .map_or(CAT_CONTESTED, |(k, _)| k);
        }
    }
    Some(category)
}

fn eval_parsed_passage(world: &World, host: &dyn NavalAirHost, owner: CountryId, parsed: &ParsedPassage, army: bool) -> bool {
    if parsed.always_closed || owner.index() >= world.st.n_countries {
        return false;
    }
    if let Some(disabled) = &parsed.disabled
        && host.script_trigger(world, disabled, owner) != Some(false)
    {
        return false;
    }
    let mut stack = [0u16; 8];
    let mut stack_len = 0usize;
    let mut overflow: Option<Vec<u16>> = None;
    for &p in &parsed.required_provinces {
        let Some(&c) = world.controller.get(p) else {
            return false;
        };
        if c == NONE || c.index() >= world.st.n_countries {
            return false;
        }
        if let Some(vec) = &mut overflow {
            if !vec.contains(&c.raw()) {
                vec.push(c.raw());
            }
        } else if !stack.get(..stack_len).unwrap_or(&[]).contains(&c.raw()) {
            if let Some(slot) = stack.get_mut(stack_len) {
                *slot = c.raw();
                stack_len += 1;
            } else {
                let mut vec = stack.to_vec();
                vec.push(c.raw());
                overflow = Some(vec);
            }
        }
    }
    let controls = overflow.as_deref().unwrap_or_else(|| stack.get(..stack_len).unwrap_or(&[]));
    if controls.is_empty() {
        return false;
    }
    let Some(category) = eval_passage_controls(
        world,
        host,
        owner,
        controls,
        parsed.is_enemy.as_ref(),
        parsed.is_friend.as_ref(),
        parsed.is_neutral.as_ref(),
    ) else {
        return false;
    };
    let mask = if army { parsed.army_mask } else { parsed.trade_mask };
    (mask & (1 << category)) != 0
}

pub fn naval_balance(world: &World, host: &dyn NavalAirHost, owner: CountryId, z: u16) -> (u64, u64) {
    let (mut friendly, mut hostile) = (0u64, 0u64);
    for f in world.naval.fleet_registry.fleets.iter().filter(|f| naval_order_zone(world, f) == Some(z) && f.mission != NavalMission::Hold) {
        let c = f.owner;
        if !world.alive.get(c as usize).copied().unwrap_or(false) {
            continue;
        }
        let points = fleet_sea_balance_points(world, host, f, z);
        if world.wars.at_war(owner.raw(), c) {
            hostile += points;
        } else if c == owner.raw() || host.is_ally(world, owner, CountryId(c)) {
            friendly += points;
        }
    }
    (friendly, hostile)
}

fn route_blockaded_with_balance(
    route: &SeaRoute,
    num_sea_zones: usize,
    prov_sea_zone: &[u16],
    mut balance: impl FnMut(u16) -> (u64, u64),
) -> bool {
    route.provinces.iter().skip(1).take(route.provinces.len().saturating_sub(2)).any(|&p| {
        let Some(&z) = prov_sea_zone.get(p as usize) else {
            return false;
        };
        if z as usize >= num_sea_zones {
            return false;
        }
        let (friendly, hostile) = balance(z);
        hostile > 0 && hostile > friendly
    })
}

/// The shortest navigation route for `owner`'s ships from `from` to any of `to`, through the sea passages
/// it may use, with its length in metres.
pub fn find_sea_navigation(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    from: u32,
    to: &[u32],
    allow_canal: bool,
) -> Option<(Vec<u32>, u64)> {
    aoww_world::sea_paths::find_navigation(&w.st.map, from, to, |a, b| sea_edge_allowed(w, host, owner, a, b, allow_canal))
        .map(|r| (r.provinces, r.distance_m))
}

/// The shortest convoy route for `owner` between the given ports, through the sea passages it may use.
pub fn convoy_route(w: &World, host: &dyn NavalAirHost, owner: CountryId, from: &[u32], to: &[u32], army: bool) -> Option<SeaRoute> {
    aoww_world::sea_paths::find_with(&w.st.map, from, to, |a, b| sea_edge_allowed(w, host, owner, a, b, army))
}

pub fn sea_edge_allowed(w: &World, host: &dyn NavalAirHost, owner: CountryId, a: u32, b: u32, army: bool) -> bool {
    if w.st.map.sea_passages.is_empty() {
        return true;
    }
    let key = (a.min(b), a.max(b));
    let Some(passage) = w.st.map.sea_passages.get(&key) else {
        return true;
    };
    if let Some(parsed) = cached_parsed_passage(w, key, passage) {
        return eval_parsed_passage(w, host, owner, &parsed, army);
    }
    let Some(rule) = &passage.rule else {
        return false;
    };
    if owner.index() >= w.st.n_countries {
        return false;
    }
    if let Some(disabled) = rule.get("is_disabled").and_then(|x| x.as_block()) {
        let triggered = if disabled.items.iter().any(|i| matches!(i.key.as_deref(), Some("tooltip" | "custom_effect_tooltip"))) {
            let mut test = disabled.clone();
            test.items.retain(|i| !matches!(i.key.as_deref(), Some("tooltip" | "custom_effect_tooltip")));
            host.script_trigger(w, &test, owner)
        } else {
            host.script_trigger(w, disabled, owner)
        };
        if triggered != Some(false) {
            return false;
        }
    }
    let Some(required) = rule.get("required_provinces").and_then(|x| x.as_block()) else {
        return false;
    };
    let mut stack = [0u16; 8];
    let mut stack_len = 0usize;
    let mut overflow: Option<Vec<u16>> = None;
    for value in required.values() {
        let Some(p) = value.as_str().and_then(|s| s.parse::<usize>().ok()) else {
            return false;
        };
        let Some(&c) = w.controller.get(p) else {
            return false;
        };
        if c == NONE || c.index() >= w.st.n_countries {
            return false;
        }
        if let Some(vec) = &mut overflow {
            if !vec.contains(&c.raw()) {
                vec.push(c.raw());
            }
        } else if !stack.get(..stack_len).unwrap_or(&[]).contains(&c.raw()) {
            if let Some(slot) = stack.get_mut(stack_len) {
                *slot = c.raw();
                stack_len += 1;
            } else {
                let mut vec = stack.to_vec();
                vec.push(c.raw());
                overflow = Some(vec);
            }
        }
    }
    let controls = overflow.as_deref().unwrap_or_else(|| stack.get(..stack_len).unwrap_or(&[]));
    if controls.is_empty() {
        return false;
    }
    let Some(category) = eval_passage_controls(
        w,
        host,
        owner,
        controls,
        rule.get("is_enemy").and_then(|x| x.as_block()),
        rule.get("is_friend").and_then(|x| x.as_block()),
        rule.get("is_neutral").and_then(|x| x.as_block()),
    ) else {
        return false;
    };
    let cat_name = match category {
        CAT_CONTESTED => "contested",
        CAT_ENEMY => "enemy",
        CAT_FRIEND => "friend",
        _ => "neutral",
    };
    rule.get(cat_name).and_then(|x| x.as_block()).and_then(|s| s.get_str(if army { "army" } else { "trade" })) == Some("yes")
}

pub fn convoy_route_open(w: &World, host: &dyn NavalAirHost, owner: CountryId, route: &SeaRoute, army: bool) -> bool {
    let _t = host.hot_profile_named("route open: sea_route::valid");
    let mut stack_edges = [(0u32, 0u32); 8];
    let mut stack_len = 0usize;
    let mut overflow_edges = Vec::new();
    let valid = lookup_route_geometry(w, route, &mut stack_edges, &mut stack_len, &mut overflow_edges);
    drop(_t);
    let _t = host.hot_profile_named("route open: edges allowed");
    let open = valid
        && if stack_len == 0 && overflow_edges.is_empty() {
            true
        } else if overflow_edges.is_empty() {
            stack_edges.get(..stack_len).is_some_and(|s| s.iter().all(|&(a, b)| sea_edge_allowed(w, host, owner, a, b, army)))
        } else {
            overflow_edges.iter().all(|&(a, b)| sea_edge_allowed(w, host, owner, a, b, army))
        };
    drop(_t);
    open
}

/// Explicit conservative gate: positive friendly presence and >50% of
/// friendly+hostile presence in EVERY traversed zone. This threshold and
/// the existing aggregate ship weights are estimates, not a vanilla formula.
pub fn invasion_sea_control(w: &World, host: &dyn NavalAirHost, owner: CountryId, route: &SeaRoute) -> bool {
    control_by_zone(w, route, |z| naval_balance(w, host, owner, z))
}

/// Capture the owner and the immutable world for one comparison. A launch,
/// new order or any other world write requires a new projection.
pub fn invasion_control_batch<'a>(w: &'a World, host: &'a dyn NavalAirHost, owner: CountryId) -> impl FnMut(&SeaRoute) -> bool + 'a {
    let mut memo = SeaBalanceMemo::default();
    move |route| {
        let controlled = control_by_zone(w, route, |z| memo.naval_balance_indexed(w, host, owner, z));
        #[cfg(feature = "test-support")]
        assert_eq!(controlled, invasion_sea_control(w, host, owner, route));
        controlled
    }
}

fn control_by_zone(w: &World, route: &SeaRoute, mut balance: impl FnMut(u16) -> (u64, u64)) -> bool {
    let mut zones = std::collections::BTreeSet::new();
    for &p in route.provinces.iter().skip(1).take(route.provinces.len().saturating_sub(2)) {
        let Some(&z) = w.st.prov_sea_zone.get(p as usize) else {
            return false;
        };
        if z as usize >= w.st.num_sea_zones {
            return false;
        }
        zones.insert(z);
    }
    !zones.is_empty()
        && zones.into_iter().all(|z| {
            let (friendly, hostile) = balance(z);
            friendly > 0 && friendly > hostile
        })
}

pub fn route_blockaded(w: &World, host: &dyn NavalAirHost, owner: CountryId, route: &SeaRoute) -> bool {
    route_blockaded_with_balance(route, w.st.num_sea_zones, &w.st.prov_sea_zone, |zone| naval_balance(w, host, owner, zone))
}

/// Use the same wartime gate and balance rule as route_blockaded_memo.
/// A change to strength is immaterial until it changes a blockade decision.
pub fn supply_blockades(w: &World, host: &dyn NavalAirHost, pairs: &[(u16, u16)]) -> Vec<bool> {
    let mut memo = SeaBalanceMemo::default();
    pairs
        .iter()
        .map(|&(owner, zone)| {
            let owner = CountryId(owner);
            owner.index() < w.st.n_countries
                && (zone as usize) < w.st.num_sea_zones
                && memo.is_owner_at_war(w, owner)
                && memo.is_blockaded(w, host, owner, zone)
        })
        .collect()
}

pub fn route_blockaded_memo(w: &World, host: &dyn NavalAirHost, owner: CountryId, route: &SeaRoute, memo: &mut SeaBalanceMemo) -> bool {
    let len = route.provinces.len();
    let owner_id = owner;
    if len < 3 || !memo.is_owner_at_war(w, owner_id) {
        return false;
    }
    let mut prev_zone = None;
    for &p in route.provinces.get(1..len - 1).unwrap_or(&[]) {
        let Some(&z) = w.st.prov_sea_zone.get(p as usize) else {
            continue;
        };
        if z as usize >= w.st.num_sea_zones || prev_zone == Some(z) {
            continue;
        }
        prev_zone = Some(z);
        if memo.is_blockaded(w, host, owner_id, z) {
            return true;
        }
    }
    false
}
