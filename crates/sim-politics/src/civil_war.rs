//! Dynamic countries and civil wars (`create_dynamic_country`, `start_civil_war`,
//! `add_civil_war_target`, `has_civil_war`). The revolters of a civil war are dynamic countries
//! (`D01` and on, `common/country_tags/zz_dynamic_countries.txt`): free tags a civil war borrows and
//! gives back. See `docs/country.md#civil-war`.
pub use aoww_world::state::civil_war::CivilWar;

use crate::leader_role_expiry::normalize_leader_role_expiries;
use crate::leader_traits::leader_group;
use crate::world_view::{split_country_books, split_event_queue, split_forces};
use crate::{AirWingType, Bin, KINDS, NO_HOP, NONE, PoliticsHost, World};
use aoww_script::{Script, ScriptValue};
use aoww_types::CountryId;
use aoww_world::ledger::Asset;
use std::collections::BTreeSet;

/// What `start_civil_war` reads from its block; every other item is an effect that runs on the revolter.
#[derive(Debug, Default)]
struct CivilWarParams {
    ideology: String,
    ruling_party: Option<String>,
    size: f64,
    army_ratio: Option<f64>,
    navy_ratio: Option<f64>,
    air_ratio: Option<f64>,
    /// `Some(None)`: `states = all`; `Some(Some(ids))`: those states; `None`: not given.
    states: Option<Option<Vec<u32>>>,
    states_filter: Option<Script>,
    capital: Option<u32>,
    keep_all_characters: bool,
    keep_unit_leaders: Vec<String>,
    keep_unit_leaders_trigger: Option<Script>,
    keep_scientists_trigger: Option<Script>,
    keep_political_leader: bool,
    keep_political_party_members: bool,
}

const PARAM_KEYS: &[&str] = &[
    "ideology",
    "ruling_party",
    "size",
    "army_ratio",
    "navy_ratio",
    "air_ratio",
    "states",
    "states_filter",
    "capital",
    "keep_all_characters",
    "keep_unit_leaders",
    "keep_unit_leaders_trigger",
    "keep_scientists_trigger",
    "keep_political_leader",
    "keep_political_party_members",
];

fn ratio(x: i64, r: f64) -> i64 {
    aoww_types::cast::f64_to_i64((x as f64 * r.clamp(0.0, 1.0)).round())
}

/// The tag a country counts as for `original_tag` checks: a dynamic country in use stands for
/// the country it split from (or was made as), any other country for itself.
pub fn original_tag_of(w: &World, c: u16) -> u16 {
    match w.countries.dynamic_original.get(c as usize) {
        Some(&o) if o != NONE => o,
        _ => c,
    }
}

pub use aoww_world::shared_reads::in_civil_war;

/// Whether country `c` has a dynamic tag (`D` and two digits).
pub fn is_dynamic_tag(w: &World, c: u16) -> bool {
    w.st.tags.get(c as usize).is_some_and(|tag| matches!(tag.as_bytes(), [b'D', a, b] if a.is_ascii_digit() && b.is_ascii_digit()))
}

/// The first dynamic country nobody uses: not alive, not borrowed, owning nothing.
pub fn free_dynamic_country(w: &World) -> Option<u16> {
    (0..aoww_types::cast::to_u16(w.st.n_countries)).find(|&c| {
        let i = c as usize;
        is_dynamic_tag(w, c)
            && w.alive.get(i) == Some(&false)
            && w.countries.dynamic_original.get(i) == Some(&NONE)
            && w.countries.dynamic_reserved.get(i) == Some(&false)
            && !crate::peace::limited::peace_references_country(w, c)
            && !w.state_owner.contains(&aoww_types::CountryId(c))
            && !w.controller.contains(&aoww_types::CountryId(c))
            && !w.divisions.iter().any(|d| d.owner == c)
    })
}

/// The civil war between `a` and `b`, in either order.
pub fn civil_war_between(world: &World, a: u16, b: u16) -> Option<CivilWar> {
    world.war.conflicts.civil_wars.iter().copied().find(|w| (w.parent == a && w.revolter == b) || (w.parent == b && w.revolter == a))
}

/// `add_civil_war_target = TAG` / `remove_civil_war_target = TAG` in the scope of `c`: the pair
/// counts as civil war participants on both sides.
pub fn set_civil_war_target(w: &mut World, c: u16, target: u16, add: bool) {
    if c == target || c as usize >= w.st.n_countries || target as usize >= w.st.n_countries {
        return;
    }
    let pair = (c.min(target), c.max(target));
    w.war.conflicts.civil_war_targets.retain(|p| *p != pair);
    if add {
        w.war.conflicts.civil_war_targets.push(pair);
        w.war.conflicts.civil_war_targets.sort_unstable();
    }
}

fn copy_slot<T: Clone>(slice: &mut [T], dst: usize, src: usize) {
    if let Some(val) = slice.get(src).cloned()
        && let Some(slot) = slice.get_mut(dst)
    {
        *slot = val;
    }
}

/// Brings the dynamic country `c` into being with the basics of `like` (its technologies,
/// ideas, doctrines, templates, conscription law and stability), and nothing else: no states,
/// forces, flags, focuses or wars. `original` is the tag it stands for.
pub fn make_dynamic_country(w: &mut World, host: &dyn PoliticsHost, c: u16, original: u16, like: Option<u16>) {
    let i = c as usize;
    wipe_dynamic_country(w, host, c);
    let (books, _) = split_country_books(w);
    if let Some(slot) = books.alive.get_mut(i) {
        *slot = true;
    }
    if let Some(slot) = books.countries.dynamic_original.get_mut(i) {
        *slot = original;
    }
    let Some(p) = like.map(|p| p as usize) else { return };
    copy_slot(&mut w.research.researched, i, p);
    copy_slot(&mut w.research.research_slots, i, p);
    if let Some(len) = w.research.current_research.get(p).map(Vec::len)
        && let Some(slot) = w.research.current_research.get_mut(i)
    {
        *slot = vec![None; len];
    }
    copy_slot(w.pools.max_fuel_column_mut(), i, p);
    crate::research_eligibility::refresh_technology_aggregates(w, CountryId(c));
    copy_slot(&mut w.politics.ideas, i, p);
    // A copied country inherits national ideas, but appointments belong to
    // the original character roster. Do not grant unstaffed advisor effects.
    if let Some(ideas) = w.politics.ideas.get_mut(i) {
        ideas.retain(|token| w.people.character_data.advisor_candidates(token).is_empty());
    }
    copy_slot(&mut w.research.doctrines.grand_doctrines, i, p);
    copy_slot(w.pools.conscription_law_column_mut(), i, p);
    copy_slot(split_forces(w).0.templates, i, p);
    copy_slot(&mut w.politics.stability, i, p);
    copy_slot(&mut w.politics.war_support, i, p);
    copy_slot(&mut w.politics.popularity, i, p);
    copy_slot(&mut w.politics.ideology, i, p);
    copy_slot(&mut w.script_vars.country_vars, i, p);
    copy_slot(&mut w.people.leader_roster, i, p);
    host.refresh_country_mods_of(w, c);
    host.refresh_line_costs_of(w, CountryId(c));
    host.refresh_template_combat_of(w, c);
}

/// Clears everything a dynamic country holds, ready to be borrowed again.
fn wipe_dynamic_country(w: &mut World, host: &dyn PoliticsHost, c: u16) {
    host.clear_dynamic_country_state(w, CountryId(c));
}

/// `create_dynamic_country = { original_tag = XXX copy_tag = YYY ...effects }`: borrows a
/// free dynamic country, makes it like `copy_tag` (else `original_tag`) and runs the effects
/// on it. Returns it, or `None` when every dynamic tag is in use.
pub fn create_dynamic_country_effect(
    w: &mut World,
    host: &dyn PoliticsHost,
    block: &Script,
    original: Option<u16>,
    copy_tag: Option<u16>,
) -> Option<u16> {
    let like = copy_tag.or(original);
    let c = free_dynamic_country(w)?;
    make_dynamic_country(w, host, c, original.map_or(NONE, |o| original_tag_of(w, o)), like);
    let effects =
        Script { items: block.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("original_tag" | "copy_tag"))).cloned().collect() };
    host.run_effects(w, &effects, CountryId(c));
    Some(c)
}

fn civil_war_params(_w: &World, block: &Script, parent: u16) -> CivilWarParams {
    let text = |key: &str| block.get(key).and_then(ScriptValue::as_str).map(str::to_owned);
    let number = |key: &str| block.get(key).and_then(ScriptValue::as_f64);
    let yes = |key: &str| block.get(key).and_then(ScriptValue::as_str) == Some("yes");
    let script = |key: &str| block.get(key).and_then(ScriptValue::as_block).cloned();
    let ids = |s: &Script| s.items.iter().filter_map(|i| i.value.as_str().map(str::to_owned)).collect::<Vec<_>>();
    let states = match block.get("states") {
        Some(ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s)) if s.eq_ignore_ascii_case("all") => Some(None),
        Some(ScriptValue::Block(b)) => Some(Some(ids(b).iter().filter_map(|s| s.parse().ok()).collect())),
        _ => None,
    };
    let _ = parent;
    CivilWarParams {
        ideology: text("ideology").unwrap_or_default(),
        ruling_party: text("ruling_party"),
        size: number("size").unwrap_or(0.5).clamp(0.0, 1.0),
        army_ratio: number("army_ratio"),
        navy_ratio: number("navy_ratio"),
        air_ratio: number("air_ratio"),
        states,
        states_filter: script("states_filter"),
        capital: number("capital").map(aoww_types::cast::f64_to_u32),
        keep_all_characters: yes("keep_all_characters"),
        keep_unit_leaders: script("keep_unit_leaders").map(|s| ids(&s)).unwrap_or_default(),
        keep_unit_leaders_trigger: script("keep_unit_leaders_trigger"),
        keep_scientists_trigger: script("keep_scientists_trigger"),
        keep_political_leader: yes("keep_political_leader"),
        keep_political_party_members: yes("keep_political_party_members"),
    }
}

/// `start_civil_war = { ... }` in the scope of `parent`: a dynamic country splits off with its
/// states, a share of the army, air force, navy and stocks, and the unit leaders that do not
/// stay; the two go to war. Returns the revolter, or `None` when the war cannot start (the
/// country is gone, it is already in a civil war, no dynamic tag is free, or no state would go).
pub fn start_civil_war(w: &mut World, host: &dyn PoliticsHost, parent: u16, block: &Script) -> Option<u16> {
    if w.alive.get(parent as usize) != Some(&true) {
        return None;
    }
    let mut staged = w.clone();
    host.prepare_civil_aircraft(&mut staged, CountryId(parent)).ok()?;
    let rebel = start_civil_war_staged(&mut staged, host, parent, block)?;
    *w = staged;
    Some(rebel)
}

fn start_civil_war_staged(world: &mut World, host: &dyn PoliticsHost, parent: u16, block: &Script) -> Option<u16> {
    if !host.train_inventory_valid(world) {
        return None;
    }
    if world.alive.get(parent as usize) != Some(&true)
        || world.war.conflicts.civil_wars.iter().any(|w| w.parent == parent || w.revolter == parent)
    {
        return None;
    }
    let params = civil_war_params(world, block, parent);
    let mut unit_kept = BTreeSet::new();
    let mut scientists_kept = BTreeSet::new();
    if !params.keep_all_characters {
        let from = (world.event_queue.script_from, world.event_queue.script_from_state);
        let queue = split_event_queue(world).0.event_queue;
        queue.script_from = parent;
        queue.script_from_state = usize::MAX;
        let mut resolved = true;
        for name in world.people.characters.get(parent as usize).cloned().unwrap_or_default() {
            let Some(&ch) = world.people.character_data.by_id.get(&name) else {
                continue;
            };
            let Some(character) = world.people.character_data.characters.get(ch as usize) else {
                continue;
            };
            for (present, trigger, kept) in [
                (character.leader.is_some() || character.navy_leader.is_some(), params.keep_unit_leaders_trigger.as_ref(), &mut unit_kept),
                (character.scientist.is_some(), params.keep_scientists_trigger.as_ref(), &mut scientists_kept),
            ] {
                if present && let Some(trigger) = trigger {
                    match host.character_scope_trigger(world, trigger, CountryId(parent), ch) {
                        Some(true) => {
                            kept.insert(ch);
                        }
                        Some(false) => {}
                        None => resolved = false,
                    }
                }
            }
        }
        let queue = split_event_queue(world).0.event_queue;
        (queue.script_from, queue.script_from_state) = from;
        if !resolved {
            return None;
        }
    }
    let size = params.size;
    let owned: Vec<usize> = (0..world.st.states.len()).filter(|&i| world.state_owner.get(i).is_some_and(|o| *o == parent)).collect();
    let mut going: Vec<usize> = match &params.states {
        Some(None) => owned.clone(),
        Some(Some(ids)) => owned.iter().copied().filter(|&i| world.st.states.get(i).is_some_and(|s| ids.contains(&s.id))).collect(),
        // Not given: every n-th state by capital province, so that `size` of them go.
        None => {
            let mut by_capital = owned.clone();
            by_capital.sort_by_key(|&i| world.st.states.get(i).map_or(u32::MAX, |s| s.capital));
            let want = aoww_types::cast::to_usize(ratio(aoww_types::cast::to_i64(by_capital.len()), size));
            by_capital
                .into_iter()
                .enumerate()
                .filter(|(k, _)| ((k + 1) * want) / owned.len().max(1) > (k * want) / owned.len().max(1))
                .map(|(_, i)| i)
                .collect()
        }
    };
    if let Some(filter) = &params.states_filter {
        going.retain(|&i| host.state_scope_trigger(world, filter, CountryId(parent), i) == Some(true));
    }
    if going.is_empty() {
        return None;
    }
    let revolter = free_dynamic_country(world)?;
    // National stock sharing includes the actual equipment and people
    // previously reserved for occupation, then each side rebuilds demand.
    crate::occupation::release_country_garrison(world, CountryId(parent)).ok()?;
    make_dynamic_country(world, host, revolter, original_tag_of(world, parent), Some(parent));
    let (p, r) = (parent as usize, revolter as usize);

    // The states: they go with the owner's core status, so the revolter works them in full.
    for &i in &going {
        let parent_core = crate::state_has_core(world, CountryId(parent), i);
        host.transfer_state(world, i, CountryId(revolter));
        if parent_core {
            host.set_state_core(world, i, CountryId(revolter), true);
        }
    }
    let inside = |w: &World, prov: u32| crate::state_of_province(w, prov).is_some_and(|s| going.contains(&s));
    let new_rebel_cap = aoww_types::ProvinceId(
        params
            .capital
            .and_then(|id| aoww_world::inspection::state_by_id(world, id))
            .filter(|i| going.contains(i))
            .and_then(|i| world.st.states.get(i).map(|s| s.capital))
            .or_else(|| {
                (0..world.controller.len())
                    .filter(|&q| world.st.is_land(q) && world.controller.get(q).is_some_and(|c| *c == revolter))
                    .max_by_key(|&q| (aoww_world::vp_of(world, q), std::cmp::Reverse(q)))
                    .map(|q| aoww_types::cast::to_u32(q))
            })
            .unwrap_or(u32::MAX),
    );
    // The parent's capital moves when it is among the states that go. Its slot is not the
    // revolter's, so it reads the same before and after the revolter's capital is set.
    let new_parent_cap = world.capital.get(p).is_some_and(|c| *c != u32::MAX && inside(world, c.raw())).then(|| {
        aoww_types::ProvinceId(
            (0..world.controller.len())
                .filter(|&q| world.st.is_land(q) && world.controller.get(q).is_some_and(|c| *c == parent))
                .max_by_key(|&q| (aoww_world::vp_of(world, q), std::cmp::Reverse(q)))
                .map_or(u32::MAX, aoww_types::cast::to_u32),
        )
    });
    let (books, _) = split_country_books(world);
    if let Some(slot) = books.capital.get_mut(r) {
        *slot = new_rebel_cap;
    }
    if let Some(new_parent_cap) = new_parent_cap
        && let Some(slot) = books.capital.get_mut(p)
    {
        *slot = new_parent_cap;
    }

    // The army: the divisions in the revolter's states first, then by id, up to the ratio.
    let army_ratio = params.army_ratio.unwrap_or(size);
    let mut army: Vec<(bool, u32)> =
        world.divisions.iter().filter(|d| d.owner == parent && d.strength > 0).map(|d| (!inside(world, d.loc), d.id)).collect();
    army.sort_unstable();
    let moving: BTreeSet<u32> =
        army.iter().take(aoww_types::cast::to_usize(ratio(aoww_types::cast::to_i64(army.len()), army_ratio))).map(|&(_, id)| id).collect();
    let (forces, _) = split_forces(world);
    for d in forces.divisions.iter_mut().filter(|d| moving.contains(&d.id)) {
        d.owner = CountryId(revolter);
        d.army = NONE;
        d.front = aoww_types::CountryId(NONE);
        d.manual = false;
        d.order = NO_HOP;
        d.next = NO_HOP;
    }
    // A crossing follows its division's new country, retaining its path,
    // arrival date and reserved hulls through the split.
    for sailing in forces.transit.sailings.iter_mut().filter(|s| s.owner == parent && moving.contains(&s.division)) {
        sailing.owner = revolter;
    }
    for a in forces.army_command.armies.iter_mut().filter(|a| a.owner == parent) {
        a.divisions.retain(|id| !moving.contains(id));
    }

    // Air force and navy: wings and fleets based in the revolter's states and ports change
    // hands with the named planes and ships their service ledgers record, then the reserves
    // divide by ratio.
    let (air, navy) = (params.air_ratio.unwrap_or(size), params.navy_ratio.unwrap_or(size));
    let mut going_wings: Vec<u32> = Vec::new();
    let (forces, _) = split_forces(world);
    let carrier_wings: BTreeSet<_> = forces.naval.carrier_air_wings.iter().filter(|r| r.ship.is_some()).map(|r| r.wing).collect();
    for w in forces.air.wings.iter_mut().filter(|w| w.owner == parent) {
        if !carrier_wings.contains(&w.id) && going.contains(&(w.base_state as usize)) {
            w.owner = revolter;
            going_wings.push(w.id);
        }
    }
    let moved_planes = host.move_service_wings_to(world, &going_wings, CountryId(revolter));
    for (from, &n) in world.pools.air_columns_mut().into_iter().zip(moved_planes.iter()) {
        if let Some(slot) = from.get_mut(p) {
            *slot -= aoww_types::cast::to_i32(n);
        }
        if let Some(slot) = from.get_mut(r) {
            *slot += aoww_types::cast::to_i32(n);
        }
    }
    let mut going_fleets: Vec<u32> = Vec::new();
    let (forces, read) = split_forces(world);
    for f in forces.naval.fleet_registry.fleets.iter_mut().filter(|f| f.owner == parent) {
        if read.controller.get(f.base_prov as usize).is_some_and(|c| *c == revolter) {
            f.owner = revolter;
            going_fleets.push(f.id);
        }
    }
    for id in going_fleets {
        host.move_named_fleet_to(world, id, CountryId(revolter));
    }
    // Finish all real hull transfers before dividing aircraft reserves.
    // Deck aircraft lost with a captured hull must not also become rebel stock.
    host.split_named_navy_to(world, CountryId(parent), CountryId(revolter), navy);
    host.reconcile_carrier_air_wings(world);
    let mut deployed_planes = [0i64; 5];
    for wing in world.air.wings.iter().filter(|w| w.owner == parent) {
        let index = match wing.wing_type {
            AirWingType::Fighter => 0,
            AirWingType::CAS => 1,
            AirWingType::StrategicBomber => 2,
            AirWingType::Transport => 3,
            AirWingType::Scout => 4,
        };
        if let Some(slot) = deployed_planes.get_mut(index) {
            *slot += wing.count as i64;
        }
    }
    let give = |from: &mut i32, to: &mut i32, r: f64| {
        let n = aoww_types::cast::to_i32(ratio(*from as i64, r));
        *from -= n;
        *to += n;
    };
    let mut reserve_split = [0u32; 5];
    for (i, (from, held)) in {
        let [fighters, cas, bombers, scouts, transports] = world.pools.air_columns_mut();
        [fighters, cas, bombers, transports, scouts]
    }
    .into_iter()
    .zip(deployed_planes)
    .enumerate()
    {
        let n = aoww_types::cast::to_i32(ratio((from.get(p).copied().unwrap_or(0) as i64 - held).max(0), air));
        if let Some(slot) = from.get_mut(p) {
            *slot -= n;
        }
        if let Some(slot) = from.get_mut(r) {
            *slot += n;
        }
        if let Some(slot) = reserve_split.get_mut(match i {
            3 => 4,
            4 => 3,
            _ => i,
        }) {
            *slot = aoww_types::cast::to_u32(n);
        }
    }
    host.split_civil_aircraft_reserves(world, CountryId(parent), CountryId(revolter), reserve_split).ok()?;
    // The rest of the navy divides: a proportional share of the named
    // ships (whole fleets first), then the ratio share of what the named
    // ships do not cover ??the aggregate totals always cover the named
    // ones, so combat and saves stay consistent.
    let named = world.naval.runtime.country_counts(parent);
    let anon_surface = (world.pools.ships.get(p).copied().unwrap_or(0) - aoww_types::cast::to_i32(named.capitals + named.screens)).max(0);
    let anon_subs = (world.pools.submarines.get(p).copied().unwrap_or(0) - aoww_types::cast::to_i32(named.submarines)).max(0);
    let n_surface = aoww_types::cast::to_i32(ratio(anon_surface as i64, navy));
    if let Some(slot) = world.pools.count_mut(Asset::Ships, p) {
        *slot -= n_surface;
    }
    if let Some(slot) = world.pools.count_mut(Asset::Ships, r) {
        *slot += n_surface;
    }
    let n_subs = aoww_types::cast::to_i32(ratio(anon_subs as i64, navy));
    if let Some(slot) = world.pools.count_mut(Asset::Submarines, p) {
        *slot -= n_subs;
    }
    if let Some(slot) = world.pools.count_mut(Asset::Submarines, r) {
        *slot += n_subs;
    }
    let (forces, _) = split_forces(world);
    forces.naval.sea_supply_shipments.retain(|s| s.owner != parent && s.owner != revolter);
    if forces.naval.sea_supply_shipments.is_empty() {
        forces.naval.sea_supply_day = u32::MAX;
    }
    let (mut c_p, mut c_r) = (world.pools.convoys.get(p).copied().unwrap_or(0), 0);
    give(&mut c_p, &mut c_r, navy);
    let total = c_p as i64 + c_r as i64;
    let reserved = |owner| {
        world.logistics.transit.sailings.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum::<i64>()
            + world.naval.sea_shipments.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum::<i64>()
            + host.lend_lease_convoys_at_sea(world, owner)
            + host.raid_reserved_convoys(world, owner)
    };
    let (physical_p, physical_r) = (
        aoww_world::shared_reads::sea_refuel_reserved_convoys(world, CountryId(parent)),
        aoww_world::shared_reads::sea_refuel_reserved_convoys(world, CountryId(revolter)),
    );
    let available = (total - physical_p - physical_r).max(0);
    let funded_p = reserved(CountryId(parent)).min(available);
    let funded_r = reserved(CountryId(revolter)).min(available - funded_p);
    let (parent_reserved, rebel_reserved) = (physical_p + funded_p, physical_r + funded_r);
    debug_assert!(parent_reserved + rebel_reserved <= total);
    c_r = aoww_types::cast::to_i32((c_r as i64).clamp(rebel_reserved, total - parent_reserved));
    c_p = aoww_types::cast::to_i32(total - c_r as i64);
    if let Some(slot) = world.pools.count_mut(Asset::Convoys, p) {
        *slot = c_p;
    }
    if let Some(slot) = world.pools.count_mut(Asset::Convoys, r) {
        *slot = c_r;
    }

    // Stocks and people, by `size`.
    let mut moved_stock = [0; KINDS];
    let mut moved_captured = [0; KINDS];
    for (k, (stock_slot, captured_slot)) in moved_stock.iter_mut().zip(moved_captured.iter_mut()).enumerate() {
        let s = world.equipment.stockpiles.get(p).and_then(|row| row.get(k)).copied().map_or(0, |v| ratio(v, size));
        let c = world.equipment.captured.get(p).and_then(|row| row.get(k)).copied().map_or(0, |v| ratio(v, size));
        if let Some(slot) = world.equipment.stock_row_mut(p).and_then(|row| row.get_mut(k)) {
            *slot -= s;
        }
        if let Some(slot) = world.equipment.stock_row_mut(r).and_then(|row| row.get_mut(k)) {
            *slot += s;
        }
        if let Some(slot) = world.equipment.captured_row_mut(p).and_then(|row| row.get_mut(k)) {
            *slot -= c;
        }
        if let Some(slot) = world.equipment.captured_row_mut(r).and_then(|row| row.get_mut(k)) {
            *slot += c;
        }
        *stock_slot = s;
        *captured_slot = c;
    }
    host.split_named_equipment_to(world, CountryId(parent), CountryId(revolter), size, &moved_stock, &moved_captured);
    let (trains, fuel, manpower, pp) = (
        ratio(world.equipment.train_stockpiles.get(p).copied().unwrap_or(0), size),
        ratio(world.pools.fuel.get(p).copied().unwrap_or(0), size),
        ratio(world.pools.manpower.get(p).copied().unwrap_or(0), size),
        aoww_types::cast::to_i32(ratio(world.politics.political_power.get(p).copied().unwrap_or(0) as i64, size)),
    );
    let transferred_trains = host.transfer_train_stock(world, CountryId(parent), CountryId(revolter), trains);
    assert!(transferred_trains.is_ok(), "civil split train inventory preflight");
    if let Some(slot) = world.pools.fuel_mut(p) {
        *slot -= fuel;
    }
    if let Some(slot) = world.pools.fuel_mut(r) {
        *slot = fuel;
    }
    if world.pools.fuel.get(p).copied() == Some(0) && world.pools.fuel.get(r).is_some_and(|&v| v > 0) {
        let (forces, _) = split_forces(world);
        copy_slot(&mut forces.air.fuel_carry, r, p);
        if let Some(slot) = forces.air.fuel_carry.get_mut(p) {
            *slot = 0;
        }
    }
    copy_slot(world.pools.max_fuel_column_mut(), r, p);
    if let Some(slot) = world.pools.manpower_mut(p) {
        *slot -= manpower;
    }
    if let Some(slot) = world.pools.manpower_mut(r) {
        *slot = manpower;
    }
    host.split_recruitment_claims(world, CountryId(parent), CountryId(revolter), size);
    if let Some(slot) = world.politics.political_power.get_mut(p) {
        *slot -= pp;
    }
    if let Some(slot) = world.politics.political_power.get_mut(r) {
        *slot = pp;
    }

    // Politics: the revolter takes the ideology (and, unless kept, that party's leader).
    let group = crate::leader_traits::ideology_group_of(world, &params.ideology);
    if let Some(slot) = world.politics.ideology.get_mut(r) {
        *slot = aoww_country::politics::Ideology::parse(Some(&group));
    }
    if let Some(party) = &params.ruling_party {
        let party_group = crate::leader_traits::ideology_group_of(world, party);
        if let Some(slot) = world.politics.ideology.get_mut(p) {
            *slot = aoww_country::politics::Ideology::parse(Some(&party_group));
        }
    }
    let revolting = leader_group(world, revolter);
    let parent_roster = world.people.leader_roster.get(p).map(Vec::as_slice).unwrap_or(&[]);
    let main = parent_roster.iter().find(|e| e.group == revolting).map(|e| e.leader.character.clone());
    let transferred = parent_roster
        .iter()
        .filter(|e| {
            e.group == revolting
                && !params.keep_all_characters
                && if main.as_ref() == Some(&e.leader.character) {
                    !params.keep_political_leader
                } else {
                    !params.keep_political_party_members
                }
        })
        .map(|e| (e.leader.character.clone(), e.ideology.clone()))
        .collect::<BTreeSet<_>>();
    if let Some(roster) = world.people.leader_roster.get_mut(p) {
        roster.retain(|e| !transferred.contains(&(e.leader.character.clone(), e.ideology.clone())));
    }
    if let Some(roster) = world.people.leader_roster.get_mut(r) {
        roster.retain(|e| transferred.contains(&(e.leader.character.clone(), e.ideology.clone())));
    }
    for expiry in &mut world.people.leader_role_expiries {
        if expiry.owner == parent && transferred.contains(&(expiry.character.clone(), expiry.ideology.clone())) {
            expiry.owner = revolter;
        }
    }
    normalize_leader_role_expiries(world);
    crate::leader_traits::sync_leader(world, host, revolter);
    crate::leader_traits::sync_leader(world, host, parent);

    // Unit leaders: those not kept go with the revolter.
    if !params.keep_all_characters {
        let mut gone: Vec<String> = Vec::new();
        for name in world.people.characters.get(p).cloned().unwrap_or_default() {
            let Some(&ch) = world.people.character_data.by_id.get(&name) else { continue };
            let Some(character) = world.people.character_data.characters.get(ch as usize) else {
                continue;
            };
            let political = transferred.iter().any(|(id, _)| id == &name);
            if character.leader.is_none() && character.navy_leader.is_none() && character.scientist.is_none() && !political {
                continue;
            }
            let kept = params.keep_unit_leaders.contains(&name) || unit_kept.contains(&ch) || scientists_kept.contains(&ch);
            if !kept {
                gone.push(name);
            }
        }
        for name in gone {
            if let Some(&ch) = world.people.character_data.by_id.get(&name) {
                host.release_captured_army_leader(world, ch);
            }
            if let Some(set) = world.people.characters.get_mut(p) {
                set.remove(&name);
            }
            if let Some(set) = world.people.characters.get_mut(r) {
                set.insert(name);
            }
        }
        let moved: BTreeSet<u32> = world
            .people
            .characters
            .get(r)
            .into_iter()
            .flat_map(|set| set.iter())
            .filter_map(|n| world.people.character_data.by_id.get(n).copied())
            .collect();
        let (forces, _) = split_forces(world);
        for a in forces.army_command.armies.iter_mut().filter(|a| a.owner == parent) {
            if a.general.is_some_and(|g| moved.contains(&g)) {
                a.general = None;
            }
        }
        for group in forces.army_command.army_groups.iter_mut().filter(|g| g.owner == parent) {
            if group.marshal.is_some_and(|ch| moved.contains(&ch)) {
                group.marshal = None;
            }
        }
        let projects = crate::world_view::split_special_projects(world).0.sp;
        for facility in &mut projects.sp_facilities {
            if facility.country == parent
                && facility.scientist.is_some_and(|s| projects.sp_scientists.get(s as usize).is_some_and(|s| moved.contains(&s.character)))
            {
                facility.scientist = None;
            }
        }
    }

    host.reconcile_naval_organization(world);
    // War, then the effects the block asks for, with FROM the country it split from.
    world.wars.declare(parent, revolter);
    world.war.war_log.push(aoww_country::ai::WarRecord { a: parent, b: revolter, since: world.day, balance: 0 });
    world.war.conflicts.civil_wars.push(CivilWar { parent, revolter, start_day: world.day });
    host.reconcile_air_hour_identities(world);
    let effects =
        Script { items: block.items.iter().filter(|i| !i.key.as_deref().is_some_and(|k| PARAM_KEYS.contains(&k))).cloned().collect() };
    let previous = world.event_queue.script_from;
    split_event_queue(world).0.event_queue.script_from = parent;
    host.run_effects(world, &effects, CountryId(revolter));
    split_event_queue(world).0.event_queue.script_from = previous;
    host.reconcile_unit_fuel_buffers(world);
    Some(revolter)
}

/// Daily: a finished civil war leaves the list, and a dynamic country that is no longer alive is given back.
pub fn tick_civil_wars(world: &mut World, host: &dyn PoliticsHost) {
    let day = world.day;
    let _ = day;
    world.war.conflicts.civil_wars.retain(|w| {
        world.alive.get(w.parent as usize) == Some(&true)
            && world.alive.get(w.revolter as usize) == Some(&true)
            && world.wars.at_war(w.parent, w.revolter)
    });
    for c in 0..aoww_types::cast::to_u16(world.st.n_countries) {
        let i = c as usize;
        if is_dynamic_tag(world, c)
            && world.alive.get(i) == Some(&false)
            && world.countries.dynamic_original.get(i).is_some_and(|&o| o != NONE)
            && world.countries.dynamic_reserved.get(i) == Some(&false)
            && !crate::peace::limited::peace_references_country(world, c)
        {
            wipe_dynamic_country(world, host, c);
        }
    }
    let alive = &world.alive;
    world.war.conflicts.civil_war_targets.retain(|&(a, b)| alive.get(a as usize) == Some(&true) && alive.get(b as usize) == Some(&true));
}

pub fn reserve_dynamic_country(w: &mut World, c: u16, reserved: bool) -> bool {
    if (c as usize) >= w.st.n_countries || !is_dynamic_tag(w, c) {
        return false;
    }
    if let Some(slot) = split_country_books(w).0.countries.dynamic_reserved.get_mut(c as usize) {
        *slot = reserved;
    }
    true
}

pub fn declare_script_civil_war(w: &mut World, host: &dyn PoliticsHost, a: u16, b: u16) -> bool {
    declare_script_civil_war_with_generator(w, host, a, b, None)
}

pub fn declare_script_civil_war_with_generator(
    w: &mut World,
    host: &dyn PoliticsHost,
    a: u16,
    b: u16,
    generator: Option<Vec<u32>>,
) -> bool {
    if a == b || w.alive.get(a as usize) != Some(&true) || w.alive.get(b as usize) != Some(&true) {
        return false;
    }
    if generator.as_ref().is_some_and(|states| !crate::wargoals::wargoal_generator_states_valid(w, states)) {
        return false;
    }
    host.declare_war_relation_with_origin(
        w,
        CountryId(a),
        CountryId(b),
        Some(crate::war_goal_origins::WarGoalOrigin {
            owner: a,
            target: b,
            kinds: vec!["civil_war".into()],
            untyped: false,
            selections: generator
                .map(|states| vec![crate::war_goal_origins::WarGoalSelection { kind: "civil_war".into(), states }])
                .unwrap_or_default(),
        }),
    );
    if !w.war.war_log.iter().any(|r| (r.a == a && r.b == b) || (r.a == b && r.b == a)) {
        w.war.war_log.push(aoww_country::ai::WarRecord { a, b, since: w.day, balance: 0 });
    }
    if civil_war_between(w, a, b).is_none() {
        w.war.conflicts.civil_wars.push(CivilWar { parent: a, revolter: b, start_day: w.day });
    }
    true
}

pub fn end_subject_script_wars(world: &mut World, subject: CountryId, end_wars: bool, end_civil_wars: bool) {
    let enemies = world
        .wars
        .enemies(subject.raw())
        .filter(|&enemy| {
            let pair = (subject.min(CountryId(enemy)).raw(), subject.max(CountryId(enemy)).raw());
            let civil = civil_war_between(world, subject.raw(), enemy).is_some() || world.war.conflicts.civil_war_targets.contains(&pair);
            if civil { end_civil_wars } else { end_wars }
        })
        .collect::<Vec<_>>();
    for enemy in enemies {
        world.wars.end(subject.raw(), enemy);
        crate::war_goal_origins::prune_war_goal_origins(world);
        world.war.war_log.retain(|r| !((r.a == subject && r.b == enemy) || (r.a == enemy && r.b == subject)));
        world
            .war
            .conflicts
            .civil_wars
            .retain(|w| !((w.parent == subject && w.revolter == enemy) || (w.parent == enemy && w.revolter == subject)));
        world.war.conflicts.civil_war_targets.retain(|&(a, b)| !(a == subject.min(CountryId(enemy)) && b == subject.max(CountryId(enemy))));
    }
}

pub fn clear_dynamic_reservation_country(w: &mut World, c: u16) {
    if let Some(r) = split_country_books(w).0.countries.dynamic_reserved.get_mut(c as usize) {
        *r = false;
    }
}

pub fn dynamic_reservations_valid(w: &World) -> bool {
    w.countries.dynamic_reserved.len() == w.st.n_countries
        && w.countries.dynamic_reserved.iter().enumerate().all(|(c, &r)| !r || is_dynamic_tag(w, aoww_types::cast::to_u16(c)))
}

pub fn state_dynamic_reservations(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    let n = w.st.n_countries;
    b.vec_len(&mut split_country_books(w).0.countries.dynamic_reserved, n);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "dynamic country reservations");
    if !b.is_err() && !dynamic_reservations_valid(w) {
        b.fail("invalid dynamic country reservations");
    }
}

/// What the winner of a civil war takes over when the other side falls: the divisions, air
/// wings, fleets, reserves, stocks, manpower and unit leaders it still has, as its own and not
/// as captured kit. Returns whether the two were in a civil war.
pub fn inherit_civil_war_loser(w: &mut World, host: &dyn PoliticsHost, winner: u16, loser: u16) -> bool {
    let mut staged = w.clone();
    if !inherit_civil_war_loser_staged(&mut staged, host, winner, loser) {
        return false;
    }
    *w = staged;
    true
}

fn inherit_civil_war_loser_staged(world: &mut World, host: &dyn PoliticsHost, winner: u16, loser: u16) -> bool {
    if civil_war_between(world, winner, loser).is_none() || winner == loser {
        return false;
    }
    let (w, l) = (winner as usize, loser as usize);
    // Refuse the entire inheritance before intelligence, cargo, garrison
    // or ownership mutations if all actual trains cannot be preserved.
    if !host.train_inventory_valid(world)
        || world.equipment.train_stockpiles.get(l).copied().unwrap_or(0)
            > i64::MAX - world.equipment.train_stockpiles.get(w).copied().unwrap_or(0)
    {
        return false;
    }
    if [&world.pools.fighters, &world.pools.cas, &world.pools.bombers, &world.pools.scouts, &world.pools.transports]
        .into_iter()
        .any(|a| a.get(w).and_then(|&wv| a.get(l).map(|&lv| wv.checked_add(lv).is_none())).unwrap_or(true))
    {
        return false;
    }
    // Return preparation cargo while the loser still owns its stocks, so
    // the winner inherits that physical equipment exactly once.
    host.retire_country_intelligence(world, CountryId(loser));
    if crate::occupation::release_country_garrison(world, CountryId(loser)).is_err() {
        return false;
    }
    // A division keeps its template: it is added to the winner's if the winner has none like it.
    let (forces, _) = split_forces(world);
    let templates = forces.templates.get(l).cloned().unwrap_or_default();
    let mut added_template = false;
    for d in forces.divisions.iter_mut() {
        if d.owner != loser {
            continue;
        }
        let template = templates.get(d.template_id as usize);
        let adopted = template.and_then(|t| {
            let winner_templates = forces.templates.get_mut(w)?;
            match winner_templates.iter().position(|x| x == t) {
                Some(at) => Some(at),
                None if winner_templates.len() < u8::MAX as usize => {
                    winner_templates.push(t.clone());
                    added_template = true;
                    Some(winner_templates.len() - 1)
                }
                None => None,
            }
        });
        match adopted {
            Some(at) => {
                d.owner = CountryId(winner);
                d.template_id = aoww_types::cast::to_u8(at);
                d.army = NONE;
                d.front = aoww_types::CountryId(NONE);
                d.manual = false;
                d.order = NO_HOP;
                d.next = NO_HOP;
            }
            None => d.strength = 0,
        }
    }
    if added_template {
        host.refresh_template_combat_of(world, winner);
    }
    let (forces, _) = split_forces(world);
    for sailing in forces.transit.sailings.iter_mut().filter(|s| s.owner == loser) {
        sailing.owner = winner;
    }
    let divisions = &*forces.divisions;
    forces.transit.sailings.retain(|s| divisions.iter().any(|d| d.id == s.division && d.owner == s.owner && d.strength > 0));
    let sailings = &forces.transit.sailings;
    forces.naval.sailing_routes.retain(|id, _| sailings.iter().any(|s| s.division == *id));
    // The losing country's daily trade books close. Its hull stock joins
    // the winner below; active division voyages keep their own reservations.
    forces.naval.sea_shipments.retain(|s| s.owner != loser && s.seller != loser);
    forces.naval.sea_supply_shipments.retain(|s| s.owner != loser);
    if forces.naval.sea_supply_shipments.is_empty() {
        forces.naval.sea_supply_day = u32::MAX;
    }
    for a in forces.army_command.armies.iter_mut().filter(|a| a.owner == loser) {
        a.divisions.clear();
        a.general = None;
    }
    if host.prepare_civil_aircraft(world, CountryId(loser)).is_err() {
        return false;
    }
    if [&world.pools.fighters, &world.pools.cas, &world.pools.bombers, &world.pools.scouts, &world.pools.transports]
        .into_iter()
        .any(|a| a.get(w).and_then(|&wv| a.get(l).map(|&lv| wv.checked_add(lv).is_none())).unwrap_or(true))
    {
        return false;
    }
    // The wings, fleets and the named planes and ships their service ledgers hold come home
    // with their totals; the aggregate counters follow the named delta.
    let mut wings: Vec<u32> = Vec::new();
    for wing in split_forces(world).0.air.wings.iter_mut().filter(|x| x.owner == loser) {
        wing.owner = winner;
        wings.push(wing.id);
    }
    let moved_planes = host.move_service_wings_to(world, &wings, CountryId(winner));
    for (from, &n) in world.pools.air_columns_mut().into_iter().zip(moved_planes.iter()) {
        if let Some(slot) = from.get_mut(l) {
            *slot -= aoww_types::cast::to_i32(n);
        }
        if let Some(slot) = from.get_mut(w) {
            *slot += aoww_types::cast::to_i32(n);
        }
    }
    for fleet in split_forces(world).0.naval.fleet_registry.fleets.iter_mut().filter(|x| x.owner == loser) {
        fleet.owner = winner;
    }
    host.move_named_navy_to(world, CountryId(loser), CountryId(winner));
    macro_rules! add {
        ($($($field:ident).+),*) => {$(
            let l_val = world.$($field).+.get(l).copied().unwrap_or_default();
            if let Some(slot) = world.$($field).+.get_mut(w) {
                *slot = slot.saturating_add(l_val);
            }
            if let Some(slot) = world.$($field).+.get_mut(l) {
                *slot = Default::default();
            }
        )*};
    }
    let trains = world.equipment.train_stockpiles.get(l).copied().unwrap_or(0);
    assert_eq!(
        host.transfer_train_stock(world, CountryId(loser), CountryId(winner), trains),
        Ok(trains),
        "civil inheritance train inventory preflight"
    );
    let reserve = [
        world.pools.fighters.get(l).copied().unwrap_or(0),
        world.pools.cas.get(l).copied().unwrap_or(0),
        world.pools.bombers.get(l).copied().unwrap_or(0),
        world.pools.scouts.get(l).copied().unwrap_or(0),
        world.pools.transports.get(l).copied().unwrap_or(0),
    ];
    if reserve.iter().any(|&n| n < 0) {
        return false;
    }
    host.inherit_sea_refuel_country(world, CountryId(loser), CountryId(winner));
    if host.inherit_recruitment_country(world, CountryId(loser), winner).is_err() {
        return false;
    }
    add!(pools.fighters, pools.cas, pools.bombers, pools.transports, pools.scouts, pools.ships, pools.submarines, pools.convoys);
    host.reconcile_sea_refuel_stock_loss(
        world,
        CountryId(winner),
        "national convoy merge counter saturated: missing physical boats/cargo lost",
    );
    if host.split_civil_aircraft_reserves(world, CountryId(loser), CountryId(winner), reserve.map(aoww_types::cast::to_u32)).is_err() {
        return false;
    }
    // The displayed integer stocks include the fractional national debit.
    // Merge actual oil, otherwise the losing country's carry becomes oil
    // again when its displayed stock is added to the winner's.
    let available = aoww_logistics::fuel::national_available(
        world.pools.fuel.get(w).copied().unwrap_or(0),
        world.air.fuel_carry.get(w).copied().unwrap_or(0),
    )
    .saturating_add(aoww_logistics::fuel::national_available(
        world.pools.fuel.get(l).copied().unwrap_or(0),
        world.air.fuel_carry.get(l).copied().unwrap_or(0),
    ))
    .min(aoww_types::cast::to_u64(world.pools.max_fuel.get(w).copied().unwrap_or(0).max(0)).saturating_mul(1_000_000));
    let new_fuel_w = aoww_types::cast::to_i64(available.div_ceil(1_000_000));
    if let Some(slot) = world.pools.fuel_mut(w) {
        *slot = new_fuel_w;
    }
    if let Some(slot) = split_forces(world).0.air.fuel_carry.get_mut(w) {
        *slot = aoww_types::cast::to_u32(aoww_types::cast::to_u64(new_fuel_w) * 1_000_000 - available);
    }
    if let Some(slot) = world.pools.fuel_mut(l) {
        *slot = 0;
    }
    if let Some(slot) = split_forces(world).0.air.fuel_carry.get_mut(l) {
        *slot = 0;
    }
    for k in 0..KINDS {
        if let Some(l_val) = world.equipment.stockpiles.get(l).and_then(|r| r.get(k)).copied()
            && let Some(slot) = world.equipment.stock_row_mut(w).and_then(|r| r.get_mut(k))
        {
            *slot += l_val;
        }
        if let Some(l_val) = world.equipment.captured.get(l).and_then(|r| r.get(k)).copied()
            && let Some(slot) = world.equipment.captured_row_mut(w).and_then(|r| r.get_mut(k))
        {
            *slot += l_val;
        }
    }
    host.inherit_named_equipment_from(world, CountryId(winner), CountryId(loser));
    if let Some(slot) = world.equipment.stock_row_mut(l) {
        *slot = [0; KINDS];
    }
    if let Some(slot) = world.equipment.captured_row_mut(l) {
        *slot = [0; KINDS];
    }
    let moved_chars = world.people.characters.get_mut(l).map(std::mem::take).unwrap_or_default();
    for name in moved_chars {
        if let Some(&ch) = world.people.character_data.by_id.get(&name) {
            host.release_captured_army_leader(world, ch);
        }
        if world
            .people
            .character_data
            .by_id
            .get(&name)
            .is_some_and(|&ch| world.people.character_data.characters.get(ch as usize).is_some_and(|c| c.leader.is_some()))
            && let Some(set) = world.people.characters.get_mut(w)
        {
            set.insert(name);
        }
    }
    host.reconcile_named_divisions(world);
    host.reconcile_air_hour_identities(world);
    host.reconcile_unit_fuel_buffers(world);
    host.reconcile_naval_organization(world);
    true
}
