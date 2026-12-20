//! Non-persistent, exact-input naval-search templates. Never a visibility cache.
use crate::NavalAirHost;
use aoww_data::defines::NavalWeatherModifiers;
use aoww_data::modifiers::CountryMods;
use aoww_economy::naval_designs::NavalEquipmentSnapshot;
use aoww_navy::naval_admiral::NavalAdmiralSkillModifiers;
pub use aoww_navy::naval_search_stats_cache::NavalSearchStatsCache;
use aoww_navy::naval_search_stats_cache::{
    SearchStatsBaseKey as BaseKey, SearchStatsEntry as Entry, SearchStatsKey as Key, SearchStatsLayer as Layer,
    SearchStatsTemplate as Template,
};
use aoww_navy::naval_ship_catalog::ResolvedDesign;
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::ShipInstance;
use aoww_world::World;
use std::collections::BTreeMap;

use crate::naval_ships::{self, NavalLiveStatsIndex};
use aoww_navy::naval_search_stats_cache::CacheCounts;
use std::sync::Arc;

static EMPTY_SEARCH_TRAITS: BTreeMap<String, f32> = BTreeMap::new();

trait KeySink {
    fn n(&mut self, x: u64) -> bool;
    fn f(&mut self, x: f32) -> bool {
        self.n(x.to_bits() as u64)
    }
    fn s(&mut self, s: &str) -> bool;
    fn opt_f(&mut self, x: Option<f32>) -> bool {
        self.n(x.is_some() as u64) && x.is_none_or(|v| self.f(v))
    }
}

impl KeySink for Key {
    fn n(&mut self, x: u64) -> bool {
        Key::n(self, x);
        true
    }
    fn s(&mut self, s: &str) -> bool {
        Key::s(self, s);
        true
    }
}

struct ByteMatcher<'a>(&'a [u8]);

impl ByteMatcher<'_> {
    fn finish(self) -> bool {
        self.0.is_empty()
    }
}

impl KeySink for ByteMatcher<'_> {
    fn n(&mut self, x: u64) -> bool {
        let Some((head, tail)) = self.0.split_first_chunk::<8>() else {
            return false;
        };
        if *head != x.to_le_bytes() {
            return false;
        }
        self.0 = tail;
        true
    }
    fn s(&mut self, s: &str) -> bool {
        if !self.n(s.len() as u64) {
            return false;
        }
        let bytes = s.as_bytes();
        let Some((head, tail)) = self.0.split_at_checked(bytes.len()) else {
            return false;
        };
        if head != bytes {
            return false;
        }
        self.0 = tail;
        true
    }
}

fn write_equipment_key(sink: &mut impl KeySink, s: Option<&NavalEquipmentSnapshot>) -> bool {
    if !sink.n(s.is_some() as u64) {
        return false;
    }
    if let Some(s) = s {
        if !sink.n(s.design_org.is_some() as u64) {
            return false;
        }
        if let Some(id) = s.design_org
            && !sink.n(id as u64)
        {
            return false;
        }
        if !sink.n(s.equipment_bonus.len() as u64) {
            return false;
        }
        for (name, v) in &s.equipment_bonus {
            if !sink.s(name) || !sink.n(v.to_bits()) {
                return false;
            }
        }
        if !sink.n(s.rewards.grants.len() as u64) {
            return false;
        }
        for (id, grant) in &s.rewards.grants {
            if !sink.n(*id) || !sink.n(grant.len() as u64) {
                return false;
            }
            for (name, v) in grant {
                if !sink.s(name) || !sink.n(v.to_bits()) {
                    return false;
                }
            }
        }
    }
    true
}

fn equipment_key(s: Option<&NavalEquipmentSnapshot>) -> Vec<u8> {
    let mut k = Key::default();
    write_equipment_key(&mut k, s);
    k.0
}

fn write_country_key(
    sink: &mut impl KeySink,
    input: Option<(&CountryMods, NavalAdmiralSkillModifiers, f32, f32, &BTreeMap<String, f32>)>,
) -> bool {
    if !sink.n(input.is_some() as u64) {
        return false;
    }
    if let Some((m, admiral, exp_damage, exp_defense, traits)) = input {
        for x in [
            m.naval_damage_factor,
            m.naval_defense_factor,
            m.navy_capital_ship_attack_factor,
            m.navy_screen_attack_factor,
            m.navy_submarine_attack_factor,
            m.navy_capital_defence,
            m.navy_screen_defence,
            m.navy_submarine_defence,
            m.naval_light_gun_hit_chance_factor,
            m.naval_heavy_gun_hit_chance_factor,
            m.naval_torpedo_hit_chance_factor,
            m.naval_torpedo_damage_reduction_factor,
            m.naval_torpedo_enemy_critical_chance_factor,
            m.naval_weather_penalty_factor,
            m.navy_anti_air_attack_factor,
            m.naval_speed_factor,
            m.navy_submarine_detection_factor,
            m.naval_detection,
            m.naval_critical_score_chance_factor,
            m.screening_efficiency,
            m.positioning,
            m.naval_coordination,
            m.naval_torpedo_screen_penetration,
            m.screening_without_screens,
            m.naval_torpedo_cooldown,
            m.naval_torpedo_reveal,
            m.naval_enemy_fleet_ratio_penalty,
            m.critical_receive_chance,
            m.naval_potf_attack,
            m.naval_potf_defense,
            m.naval_night_attack,
            m.navy_capital_ship_attack_against,
            m.ships_at_battle_start,
        ] {
            if !sink.f(x) {
                return false;
            }
        }
        if !sink.opt_f(admiral.damage) || !sink.opt_f(admiral.defense) || !sink.f(exp_damage) || !sink.f(exp_defense) {
            return false;
        }
        if !sink.n(traits.len() as u64) {
            return false;
        }
        for (name, v) in traits {
            if !sink.s(name) || !sink.f(*v) {
                return false;
            }
        }
    }
    true
}

fn country_key(input: Option<(&CountryMods, NavalAdmiralSkillModifiers, f32, f32, &BTreeMap<String, f32>)>) -> Vec<u8> {
    let mut k = Key::default();
    write_country_key(&mut k, input);
    k.0
}

fn write_final_tail_key(
    sink: &mut impl KeySink,
    ratio: Option<u16>,
    penalties: [f32; 3],
    zone: u16,
    weather: Option<NavalWeatherModifiers>,
) -> bool {
    if !sink.n(ratio.is_some() as u64) {
        return false;
    }
    if let Some(r) = ratio
        && !sink.n(r as u64)
    {
        return false;
    }
    for x in penalties {
        if !sink.f(x) {
            return false;
        }
    }
    if !sink.n(zone as u64) || !sink.n(weather.is_some() as u64) {
        return false;
    }
    if let Some(w) = weather {
        for x in [w.hit_chance, w.speed, w.detection] {
            if !sink.f(x) {
                return false;
            }
        }
    }
    true
}

pub use crate::naval_construction::designs::ServiceDesignCache as RecipeProjectionCache;

/// Snapshot of one hull for this search, already sorted by runtime id.
/// Each job owns its old layers. Workers never touch another hull's entry.
struct Job<'a> {
    ship: &'a ShipInstance,
    zone: u16,
    slot: usize,
    entry: Option<Box<Entry>>,
    ratio: Option<u16>,
    combat: Option<CombatShip>,
}

/// The input follows ShipRuntime::active_ships, with one row per id.
/// An invalid fit does not query fuel or leave a strength template.
pub(crate) fn build_search_templates<'a>(
    cache: &mut NavalSearchStatsCache,
    w: &'a World,
    host: &dyn NavalAirHost,
    candidates: &[(&'a ShipInstance, u16)],
    weather: &[NavalWeatherModifiers],
    mut fuel_ratio: impl FnMut(&World, &ShipInstance, &ResolvedDesign) -> Option<u16>,
    mut accept: impl FnMut(&ShipInstance, u16, CombatShip),
) {
    use rayon::prelude::*;

    let workers = rayon::current_num_threads().min(8);
    if !aoww_types::parallel::NAVAL_SEARCH_STATS_SHIPS.open(candidates.len())
        || workers == 1
        || !host.independent_modifier_reads()
        || host.cache_mode_bypassed()
    {
        let mut live = NavalLiveStatsIndex::new(w);
        let mut recipes = RecipeProjectionCache::default();
        for &(s, zone) in candidates {
            let local = weather.get(zone as usize).copied();
            if let Ok(ship) = ship_with_fuel_indexed(cache, w, host, s, zone, local, &mut fuel_ratio, &mut recipes, &mut live) {
                accept(s, zone, ship);
            }
        }
        return;
    }

    let profile = cache.profile;
    // Keep small searches on one batch per worker. Oversubscribe dense
    // searches so a cold design cluster cannot stall an entire partition.
    let parts = if candidates.len() >= 2048 { workers * 2 } else { workers };
    let chunk = candidates.len().div_ceil(parts).max(64);
    // Group by the service recipe key only within this snapshot. Resolve in
    // first-ship order so worker boundaries never duplicate a fit or failure.
    let mut slots = std::collections::HashMap::new();
    let mut representatives = Vec::new();
    let mut jobs: Vec<_> = candidates
        .iter()
        .map(|&(ship, zone)| {
            let slot = *slots.entry((ship.owner, ship.hull.as_str(), ship.variant.as_ref())).or_insert_with(|| {
                let i = representatives.len();
                representatives.push(ship);
                i
            });
            Job { ship, zone, slot, entry: cache.entries.remove(&ship.id.0), ratio: None, combat: None }
        })
        .collect();
    let designs: Vec<_> = {
        let _phase = host.hot_profile_named("nav templates resolve");
        representatives.into_par_iter().with_min_len(8).map(|ship| resolve_design(w, host, ship, profile).ok()).collect()
    };
    // One memo for the entire tick also serves the later strength capture.
    {
        let _phase = host.hot_profile_named("nav templates fuel");
        for job in &mut jobs {
            if let Some(Some(design)) = designs.get(job.slot)
                && w.countries.country_mods.get(job.ship.owner as usize).is_some()
            {
                job.ratio = fuel_ratio(w, job.ship, design);
            }
        }
    }
    let _phase = host.hot_profile_named("nav templates assemble");
    let counts: Vec<_> = jobs
        .par_chunks_mut(chunk)
        .map(|batch| {
            let mut live = NavalLiveStatsIndex::new(w);
            let mut counts = CacheCounts::default();
            for job in batch {
                let Some(Some(design)) = designs.get(job.slot) else { continue };
                job.combat = assemble(
                    &mut job.entry,
                    &mut counts,
                    profile,
                    w,
                    host,
                    job.ship,
                    design,
                    job.zone,
                    weather.get(job.zone as usize).copied(),
                    |_, _, _| job.ratio,
                    &mut live,
                )
                .ok();
            }
            counts
        })
        .collect();
    drop(_phase);
    cache.counts.lookups += jobs.len() as u64;
    for c in counts {
        cache.counts.base_misses += c.base_misses;
        cache.counts.country_misses += c.country_misses;
        cache.counts.final_misses += c.final_misses;
    }
    for job in jobs {
        if let (Some(combat), Some(entry)) = (job.combat, job.entry) {
            cache.entries.insert(job.ship.id.0, entry);
            accept(job.ship, job.zone, combat);
        }
    }
}

fn selected_design<'a>(
    recipes: &'a mut RecipeProjectionCache,
    w: &World,
    host: &dyn NavalAirHost,
    ship: &ShipInstance,
    profile: bool,
) -> Result<&'a Arc<ResolvedDesign>, String> {
    recipes.get_or_insert_with(ship, || resolve_design(w, host, ship, profile))
}

fn resolve_design(w: &World, host: &dyn NavalAirHost, ship: &ShipInstance, profile: bool) -> Result<Arc<ResolvedDesign>, String> {
    let _profile = profile.then(|| host.hot_profile_named("search stats select+compose"));
    let recipe = crate::naval_construction::designs::select_naval_service_recipe(w, Some(host), ship).map_err(|e| e.to_string())?;
    w.naval.composed_designs.compose_shared(&w.st.naval_catalog, recipe).map_err(|e| format!("{e:?}"))
}

pub fn ship_with_fuel_indexed<'a>(
    cache: &mut NavalSearchStatsCache,
    w: &'a World,
    host: &dyn NavalAirHost,
    s: &ShipInstance,
    zone: u16,
    weather: Option<NavalWeatherModifiers>,
    fuel_ratio: impl FnMut(&World, &ShipInstance, &ResolvedDesign) -> Option<u16>,
    recipe_cache: &mut RecipeProjectionCache,
    live_index: &mut NavalLiveStatsIndex<'a>,
) -> Result<CombatShip, String> {
    cache.counts.lookups += 1;
    let design = selected_design(recipe_cache, w, host, s, cache.profile)?;
    let mut entry = cache.entries.remove(&s.id.0);
    let result = assemble(&mut entry, &mut cache.counts, cache.profile, w, host, s, design, zone, weather, fuel_ratio, live_index);
    if let Some(entry) = entry {
        cache.entries.insert(s.id.0, entry);
    }
    result
}

fn assemble<'a>(
    entry: &mut Option<Box<Entry>>,
    counts: &mut CacheCounts,
    profile: bool,
    w: &'a World,
    host: &dyn NavalAirHost,
    s: &ShipInstance,
    design: &Arc<ResolvedDesign>,
    zone: u16,
    weather: Option<NavalWeatherModifiers>,
    mut fuel_ratio: impl FnMut(&World, &ShipInstance, &ResolvedDesign) -> Option<u16>,
    live_index: &mut NavalLiveStatsIndex<'a>,
) -> Result<CombatShip, String> {
    let snapshot = w.naval.equipment_snapshots.get(&s.id.0);
    let class_hit = w.st.naval_catalog.classes.get(&s.class).map_or(1.0, |c| c.hit_profile_mult).to_bits();
    let base_matches = entry.as_ref().is_some_and(|e| {
        e.key.class_hit == class_hit && e.key.role == s.role && std::sync::Arc::ptr_eq(&e.key.design, design) && {
            let mut matcher = ByteMatcher(&e.key.equipment);
            write_equipment_key(&mut matcher, snapshot) && matcher.finish()
        }
    });
    if !base_matches {
        let _profile = profile.then(|| host.hot_profile_named("search stats base miss"));
        counts.base_misses += 1;
        let key = BaseKey { design: std::sync::Arc::clone(design), class_hit, role: s.role, equipment: equipment_key(snapshot) };
        let mut combat = CombatShip::from_shared_design(s, &w.st.naval_catalog, design);
        if let Some(snapshot) = snapshot {
            combat.stats.apply_equipment_bonus(&snapshot.combined_bonus());
        }
        *entry = Some(Box::new(Entry { key, base: Template::capture(&combat), country: None, final_layer: None }));
    }
    let m_opt = w.countries.country_mods.get(s.owner as usize);
    let (admiral, traits, exp_damage, exp_defense) = if m_opt.is_some() && w.naval.runtime.ship(s.id).is_none() {
        // The id-based originals only see ships registered in the runtime: no admiral, traits or experience.
        let none_damage = aoww_navy::naval_ships::naval_ship_experience_modifier(None, w.st.defines.navy_ship_experience.damage);
        let none_defense = aoww_navy::naval_ships::naval_ship_experience_modifier(None, w.st.defines.navy_ship_experience.defense);
        (Default::default(), &EMPTY_SEARCH_TRAITS, none_damage, none_defense)
    } else if m_opt.is_some() {
        let _profile = profile.then(|| host.hot_profile_named("search stats live country inputs"));
        let (admiral, traits) = live_index.ship_admiral_and_traits(w, host, s);
        let exp_damage = naval_ships::naval_ship_experience_modifier_for_ship(w, s, w.st.defines.navy_ship_experience.damage);
        let exp_defense = naval_ships::naval_ship_experience_modifier_for_ship(w, s, w.st.defines.navy_ship_experience.defense);
        (admiral, traits, exp_damage, exp_defense)
    } else {
        (Default::default(), &EMPTY_SEARCH_TRAITS, 0.0, 0.0)
    };
    let e = entry.as_mut().ok_or_else(|| String::from("base inserted"))?;
    let country_matches = e.country.as_ref().is_some_and(|c| {
        let mut matcher = ByteMatcher(&c.key);
        let key_input = m_opt.map(|m| (m, admiral, exp_damage, exp_defense, traits));
        write_country_key(&mut matcher, key_input) && matcher.finish()
    });
    if !country_matches {
        let _profile = profile.then(|| host.hot_profile_named("search stats country miss"));
        counts.country_misses += 1;
        let key_input = m_opt.map(|m| (m, admiral, exp_damage, exp_defense, traits));
        let key = country_key(key_input);
        let mut combat = e.base.assemble(s);
        if let Some(m) = m_opt {
            naval_ships::apply_naval_country_stats(
                &mut combat,
                &naval_ships::NavalCountryStatsInputs {
                    m: *m,
                    admiral,
                    traits: traits.clone(),
                    experience_damage: exp_damage,
                    experience_defense: exp_defense,
                },
            );
        }
        e.country = Some(Layer { key, template: Template::capture(&combat) });
        e.final_layer = None;
    }
    let rules = &w.st.defines.supply_routing;
    let penalties = [rules.navy_out_of_fuel_attack_factor, rules.navy_out_of_fuel_torpedo_factor, rules.navy_out_of_fuel_speed_factor];
    // Query only after country inputs succeed. The accessor retains the
    // per-hull no-fuel gate, even when sharing an invocation-local fleet ratio.
    let ratio = if m_opt.is_some() {
        let _profile = profile.then(|| host.hot_profile_named("search stats live fuel ratio"));
        fuel_ratio(w, s, design)
    } else {
        None
    };
    let final_matches = e.final_layer.as_ref().is_some_and(|c| {
        let mut matcher = ByteMatcher(&c.key);
        write_final_tail_key(&mut matcher, ratio, penalties, zone, weather) && matcher.finish()
    });
    if !final_matches {
        let _profile = profile.then(|| host.hot_profile_named("search stats final miss"));
        counts.final_misses += 1;
        let final_key = Key::final_tail(ratio, penalties, zone, weather);
        let mut combat = e.country.as_ref().ok_or_else(|| String::from("country inserted"))?.template.assemble(s);
        if m_opt.is_some() {
            naval_ships::apply_naval_fuel_stats(&mut combat, ratio, penalties);
        }
        if let Some(effects) = weather {
            naval_ships::apply_naval_weather(&mut combat, effects);
        }
        e.final_layer = Some(Layer { key: final_key, template: Template::capture(&combat) });
    }
    let mut combat = e.final_layer.as_ref().ok_or_else(|| String::from("final inserted"))?.template.assemble(s);
    {
        let _profile = profile.then(|| host.hot_profile_named("search stats live support"));
        live_index.apply_live_support_stats(w, host, s, &mut combat);
    }
    {
        let _profile = profile.then(|| host.hot_profile_named("search stats live carrier planes"));
        live_index.live_carrier_planes(w, host, &mut combat);
    }
    Ok(combat)
}
