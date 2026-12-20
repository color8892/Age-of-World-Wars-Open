//! Occupation: compliance, resistance and its spread, garrisons and occupation laws.

use super::{
    Bin, CountryId, KINDS, NO_HOP, NONE, PoliticsHost, ResourceSabotage, Static, World, resistance_after_daily_change, state_has_core,
    state_of_province, state_population,
};
use crate::exile::{exile_capitulated, exile_host, legitimacy};
use crate::occupation_threshold_schedule::{occupation_threshold_modifier, schedule_occupation_thresholds};
use crate::world_view::{split_control, split_forces};
use aoww_country::ai::BuildingKind;
use aoww_data::occupation_laws::OccupationLaw;
use aoww_types::rng::{self, Stream};

pub struct StateStaticVpCache {
    st: std::sync::Weak<Static>,
    pub vp: Vec<i32>,
}

impl StateStaticVpCache {
    fn build(st: &std::sync::Arc<Static>) -> Self {
        let vp = st
            .states
            .iter()
            .map(|state| {
                state
                    .provinces
                    .iter()
                    .map(|&p| {
                        aoww_types::cast::to_i32(i64::from(st.vp.get(p as usize).copied().unwrap_or(0)).clamp(0, i64::from(i32::MAX)))
                    })
                    .sum()
            })
            .collect();
        Self { st: std::sync::Arc::downgrade(st), vp }
    }
}

thread_local! {
    static STATE_STATIC_VP_CACHE: std::cell::RefCell<Option<std::rc::Rc<StateStaticVpCache>>> =
        const { std::cell::RefCell::new(None) };
}

pub fn state_static_vp_cache(host: &dyn PoliticsHost, st: &std::sync::Arc<Static>) -> std::rc::Rc<StateStaticVpCache> {
    if host.cache_bypassed() {
        return std::rc::Rc::new(StateStaticVpCache::build(st));
    }
    STATE_STATIC_VP_CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        let valid = slot.as_ref().is_some_and(|c| c.st.strong_count() > 0 && std::ptr::eq(c.st.as_ptr(), std::sync::Arc::as_ptr(st)));
        if !valid {
            *slot = None;
        }
        std::rc::Rc::clone(slot.get_or_insert_with(|| std::rc::Rc::new(StateStaticVpCache::build(st))))
    })
}

/// Close a country's real garrison reservation before inheritance or spoils
/// transfers its national pool. This does not grant any license rights.
pub fn release_country_garrison(w: &mut World, owner: CountryId) -> Result<(), String> {
    let c = owner.index();
    if c >= w.st.n_countries {
        return Err("invalid garrison country".into());
    }
    let Some(pool_mp) = w.pools.manpower_mut(c) else {
        return Err("invalid garrison country".into());
    };
    let Some(garrison_mp) = w.occupation.garrison_manpower.get_mut(c) else {
        return Err("invalid garrison country".into());
    };
    let manpower = pool_mp.checked_add(*garrison_mp).ok_or("garrison manpower return overflow")?;
    let Some(stock_slot) = w.equipment.stock_row_mut(c) else {
        return Err("invalid garrison country".into());
    };
    let Some(garrison_eq) = w.occupation.garrison_equipment.get_mut(c) else {
        return Err("invalid garrison country".into());
    };
    let mut stock = *stock_slot;
    for (dst, &src) in stock.iter_mut().zip(garrison_eq.iter()) {
        *dst = dst.checked_add(src).ok_or("garrison equipment return overflow")?;
    }
    *pool_mp = manpower;
    *garrison_mp = 0;
    *stock_slot = stock;
    *garrison_eq = [0; KINDS];
    if let (Some(garrison_lots), Some(stock_lots)) = w.equipment.named_garrison_and_stock_mut(c) {
        let lots = std::mem::take(garrison_lots);
        stock_lots.merge(lots);
    }
    Ok(())
}

pub fn tick_occupation(w: &mut World, host: &dyn PoliticsHost) {
    refresh_garrisons(w, host);
    let initial_compliance =
        aoww_types::cast::f64_to_u16(f64::from((w.st.defines.initial_state_compliance * 100.0).round().clamp(0.0, 10_000.0)));
    let initial_resistance =
        aoww_types::cast::f64_to_u16(f64::from((w.st.defines.initial_state_resistance * 100.0).round().clamp(0.0, 10_000.0)));
    let reenable_target =
        aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_target_to_reenable * 100.0).round().clamp(0.0, 10_000.0)));
    // Engine rules (docs/country.md#occupation-engine-rules): lost-state
    // memory decays daily; a change between occupiers keeps part of the
    // compliance; a former occupier regaining a state recovers its memory.
    let memory_decay =
        aoww_types::cast::f64_to_u16(f64::from((w.st.defines.compliance_decay_lost_states * 100.0).round().clamp(0.0, 10_000.0)));
    w.occupation.compliance_memory.retain_mut(|row| {
        row.2 = row.2.saturating_sub(memory_decay);
        row.2 > 0
    });
    let keep = (1.0 + w.st.defines.compliance_factor_on_controller_change).clamp(0.0, 1.0);
    let static_vp = state_static_vp_cache(host, &w.st);
    for (i, state) in w.st.states.iter().enumerate() {
        let controller = w.controller.get(state.capital as usize).copied().unwrap_or(aoww_types::CountryId::NONE);
        let original = aoww_world::inspection::resisting_country(w, i);
        let resists = host.resists(w, i, CountryId(controller.raw()));
        let core = controller != NONE && state_has_core(w, controller, i) && !resists;
        let compliance_owner = w.occupation.state_compliance_owner.get(i).copied().unwrap_or(NONE);
        if compliance_owner != controller {
            let previous = compliance_owner;
            let old = w.occupation.state_compliance.get(i).copied().unwrap_or(0);
            // The legal owner's own compliance is not an occupation to remember.
            let state_owner = w.state_owner.get(i).copied().unwrap_or(aoww_types::CountryId::NONE);
            let occupied_before = previous != NONE && previous != state_owner && !state_has_core(w, CountryId(previous), i);
            if occupied_before && old > 0 {
                let key = (aoww_types::cast::to_u16(i), previous);
                match w.occupation.compliance_memory.binary_search_by_key(&key, |r| (r.0, r.1)) {
                    Ok(at) => {
                        if let Some(slot) = w.occupation.compliance_memory.get_mut(at) {
                            slot.2 = old;
                        }
                    }
                    Err(at) => w.occupation.compliance_memory.insert(at, (key.0, key.1, old)),
                }
            }
            let remembered = match w
                .occupation
                .compliance_memory
                .binary_search_by_key(&(aoww_types::cast::to_u16(i), controller), |r| (r.0, aoww_types::CountryId(r.1)))
            {
                Ok(at) => w.occupation.compliance_memory.remove(at).2,
                Err(_) => 0,
            };
            if let Some(slot) = w.occupation.state_compliance_owner.get_mut(i) {
                *slot = controller.raw();
            }
            let starting_compliance = if core || controller == NONE || controller == original {
                0.0
            } else {
                host.geographic_state_modifier(w, i, "starting_compliance")
            };
            if let Some(slot) = w.occupation.state_compliance.get_mut(i) {
                *slot = if core {
                    10_000
                } else if controller == NONE || controller == original {
                    0
                } else {
                    let kept = if occupied_before { aoww_types::cast::f64_to_u16(f64::from((old as f32 * keep).round())) } else { 0 };
                    aoww_types::cast::f64_to_u16((initial_compliance as f64 + starting_compliance * 10_000.0).round().clamp(0.0, 10_000.0))
                        .max(kept)
                        .max(remembered)
                        .min(10_000)
                };
            }
            if let Some(slot) = w.occupation.state_compliance_growth_remainder.get_mut(i) {
                *slot = 0;
            }
            if let Some(slot) = w.occupation.state_resistance.get_mut(i) {
                *slot = if core { 0 } else { initial_resistance };
            }
            if let Some(slot) = w.occupation.state_resistance_target.get_mut(i) {
                *slot = 0;
            }
            if let Some(slot) = w.occupation.state_resistance_boost.get_mut(i) {
                *slot = 0;
            }
        } else if core {
            if let Some(slot) = w.occupation.state_compliance.get_mut(i) {
                *slot = 10_000;
            }
            if let Some(slot) = w.occupation.state_compliance_growth_remainder.get_mut(i) {
                *slot = 0;
            }
            if let Some(slot) = w.occupation.state_resistance.get_mut(i) {
                *slot = 0;
            }
        } else if controller != NONE {
            let law = occupation_law_for(w, controller.raw(), original);
            let modifier = w.st.occupation_laws.laws.get(law as usize);
            let coverage = w.occupation.state_garrison_coverage.get(i).copied().unwrap_or(0) as i32;
            let has_claim = w.state_grid.state_claims.get(i).is_some_and(|claims| claims.binary_search(&controller.raw()).is_ok());
            // NResistance target values are percentage points; convert
            // them to the state's hundredths-of-a-point storage scale.
            let stability_loss = 1000 - aoww_world::shared_reads::stability_eff(w, controller.raw());
            let mut vp = static_vp.vp.get(i).copied().unwrap_or(0);
            if !w.countries.vp_extra.is_empty() {
                for &(p, added) in &w.countries.vp_extra {
                    if state_of_province(w, p) == Some(i) {
                        let raw = w.st.vp.get(p as usize).copied().unwrap_or(0);
                        let base = aoww_types::cast::to_i32(i64::from(raw).clamp(0, i64::from(i32::MAX)));
                        let actual = aoww_types::cast::to_i32((i64::from(raw) + i64::from(added)).clamp(0, i64::from(i32::MAX)));
                        vp += actual - base;
                    }
                }
            }
            let vp_bonus =
                w.st.defines
                    .resistance_target_vp_thresholds
                    .iter()
                    .filter(|(threshold, _)| vp as f32 >= *threshold)
                    .max_by(|(a, _), (b, _)| a.total_cmp(b))
                    .map_or(0.0, |(_, modifier)| *modifier);
            let population = state_population(w, i);
            let pop_penalty = if population < w.st.defines.resistance_pop_very_low_cutoff {
                w.st.defines.resistance_target_pop_very_low
            } else if population < w.st.defines.resistance_pop_low_cutoff {
                w.st.defines.resistance_target_pop_low
            } else {
                0.0
            };
            let law_target = aoww_types::cast::f64_to_i32(
                ((modifier.map_or(0.0, |l| l.resistance_target) as f64
                    + host.geographic_state_modifier(w, i, "resistance_target")
                    + host.direct_state_occupied_modifier(w, i, "resistance_target_on_our_occupied_states"))
                    * 10_000.0)
                    .round()
                    .clamp(i32::MIN as f64 / 4.0, i32::MAX as f64 / 4.0),
            );
            let stability_target = aoww_types::cast::f64_to_i32(f64::from(
                (stability_loss as f32 * w.st.defines.resistance_target_per_stability_loss * 10.0).round(),
            ));
            let peace_target = if w.wars.any(controller.raw()) {
                0
            } else {
                aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_target_at_peace * 100.0).round()))
            };
            // A government in exile that capitulated still counts as capitulated, and its
            // legitimacy raises resistance (`RESISTANCE_TARGET_MODIFIER_OCCUPIED_IS_EXILE_MIN..MAX`).
            let capitulated_target = if !w.alive.get(original as usize).copied().unwrap_or(true) || exile_capitulated(w, original) {
                aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_target_capitulated * 100.0).round()))
            } else {
                0
            };
            let exile_target = if exile_host(w, original).is_some() {
                let d = &w.st.defines;
                let unit = aoww_types::cast::f64_to_f32(legitimacy(w, original) / d.gie_max_legitimacy.max(1.0) as f64);
                aoww_types::cast::f64_to_i32(f64::from(
                    ((d.resistance_target_exile_min + (d.resistance_target_exile_max - d.resistance_target_exile_min) * unit) * 100.0)
                        .round(),
                ))
            } else {
                0
            };
            let claim_target = if has_claim { w.st.defines.resistance_target_has_claim } else { 0.0 };
            let pre_compliance = (aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_target_base * 100.0).round()))
                + stability_target
                + aoww_types::cast::f64_to_i32(f64::from((vp_bonus * 100.0).round()))
                + aoww_types::cast::f64_to_i32(f64::from((pop_penalty * 100.0).round()))
                + peace_target
                + capitulated_target
                + exile_target
                + aoww_types::cast::f64_to_i32(f64::from((claim_target * 100.0).round()))
                + law_target
                + (1000 - coverage) * 3
                + w.occupation.state_resistance_boost.get(i).copied().unwrap_or(0) as i32
                + crate::value_flags::resistance_mod_total(w, i, original, controller.raw())) as i64;
            // The target reads today's compliance before this state's growth
            // (docs/country.md#compliance-resistance-rule).
            let compliance_now = w.occupation.state_compliance.get(i).copied().unwrap_or(0);
            let target = aoww_data::defines::resistance_target::finish(
                pre_compliance,
                i64::from(compliance_now),
                w.st.defines.resistance_target_min_non_compliance_raw,
                w.st.defines.resistance_target_per_compliance_raw,
            )
            .map_or(0, aoww_types::cast::to_i32);
            if let Some(slot) = w.occupation.state_resistance_target.get_mut(i) {
                *slot = aoww_types::cast::to_u16(target);
            }
            if !modifier.is_some_and(|l| l.no_compliance_gain) && host.geographic_state_modifier(w, i, "no_compliance_gain") <= 0.0 {
                let peaceful_modifier = if w.wars.any(controller.raw()) { 0.0 } else { w.st.defines.compliance_growth_at_peace };
                let claim_modifier = if has_claim { w.st.defines.compliance_growth_has_claim } else { 0.0 };
                // Occupation-law `compliance_gain` is an additive
                // percentage-point change to the NResistance base. Peace
                // and claim bonuses in NResistance are relative modifiers.
                let base_growth = w.st.defines.compliance_growth_base as f64
                    + modifier.map_or(0.0, |l| l.compliance_gain as f64)
                    + host.geographic_state_modifier(w, i, "compliance_gain");
                let growth_modifier = (1.0
                    + (peaceful_modifier + claim_modifier) as f64 / 100.0
                    + host.geographic_state_modifier(w, i, "compliance_growth")
                    + host.direct_state_occupied_modifier(w, i, "compliance_growth_on_our_occupied_states"))
                .max(0.0);
                // A government in exile's legitimacy adds decay after the growth bounds
                // (`COMPLIANCE_DECAY_PER_EXILE_LEGITIMACY` at full legitimacy).
                let exile_decay = if crate::exile::exile_host(w, original).is_some() {
                    w.st.defines.compliance_decay_exile_legitimacy as f64 * crate::exile::legitimacy(w, original)
                        / w.st.defines.gie_max_legitimacy.max(1.0) as f64
                } else {
                    0.0
                };
                // Engine rule: decay rising with compliance, so it settles
                // where growth meets it (COMPLIANCE_DECAY_AT_MAX_COMPLIANCE at 100%).
                let high_decay = w.st.defines.compliance_decay_at_max as f64 * compliance_now as f64 / 10_000.0;
                let daily_growth = (base_growth * growth_modifier)
                    .clamp(w.st.defines.compliance_growth_min as f64, w.st.defines.compliance_growth_max as f64)
                    + exile_decay
                    + high_decay;
                // Compliance is stored in hundredths of a percentage
                // point. Carry micro-units so modifiers such as +10%
                // still affect slow growth instead of rounding away daily.
                let growth_micro = aoww_types::cast::f64_to_i64((daily_growth * 100.0 * 1_000_000.0).round());
                let supported_micro = growth_micro * coverage as i64 / 1000;
                let accumulated = w.occupation.state_compliance_growth_remainder.get(i).copied().unwrap_or(0) as i64 + supported_micro;
                let whole_gain = accumulated / 1_000_000;
                let current = compliance_now as i64;
                let next = current + whole_gain;
                let bounded = next.clamp(0, 10_000);
                if let Some(slot) = w.occupation.state_compliance.get_mut(i) {
                    *slot = aoww_types::cast::to_u16(bounded);
                }
                if let Some(slot) = w.occupation.state_compliance_growth_remainder.get_mut(i) {
                    *slot = if bounded != next { 0 } else { aoww_types::cast::to_i32(accumulated % 1_000_000) };
                }
            }
            let current = w.occupation.state_resistance.get(i).copied().unwrap_or(0) as i32;
            let growth_min = aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_growth_min * 100.0).ceil()));
            let growth_max = aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_growth_max * 100.0).round()));
            let growth = aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_growth_base * 100.0).round()))
                .clamp(growth_min, growth_max.max(growth_min));
            let growth = aoww_types::cast::f64_to_i32(
                (growth as f64
                    * (1.0
                        + host.geographic_state_modifier(w, i, "resistance_growth")
                        + host.direct_state_occupied_modifier(w, i, "resistance_growth_on_our_occupied_states"))
                    .max(0.0))
                .round()
                .clamp(0.0, i32::MAX as f64),
            );
            let claim_decay_modifier = if has_claim { w.st.defines.resistance_decay_has_claim } else { 0.0 };
            let resistance_percent = current as f32 / 100.0;
            let decay_factor =
                w.st.defines
                    .resistance_decay_modifier_factors
                    .iter()
                    .filter(|(threshold, _)| resistance_percent < *threshold)
                    .min_by(|(a, _), (b, _)| a.total_cmp(b))
                    .map_or(0.0, |(_, modifier)| *modifier);
            let decay_min = aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_decay_min * 100.0).ceil()));
            let decay_max = aoww_types::cast::f64_to_i32(f64::from((w.st.defines.resistance_decay_max * 100.0).round()));
            let decay = aoww_types::cast::f64_to_i32(f64::from(
                (w.st.defines.resistance_decay_base * (1.0 + (claim_decay_modifier + decay_factor) / 100.0) * 100.0).round(),
            ))
            .clamp(decay_min, decay_max.max(decay_min));
            let decay = aoww_types::cast::f64_to_i32(
                (decay as f64
                    * (1.0
                        + host.geographic_state_modifier(w, i, "resistance_decay")
                        + host.direct_state_occupied_modifier(w, i, "resistance_decay_on_our_occupied_states"))
                    .max(0.0))
                .round()
                .clamp(0.0, i32::MAX as f64),
            );
            if let Some(slot) = w.occupation.state_resistance.get_mut(i) {
                *slot = aoww_types::cast::to_u16(resistance_after_daily_change(current, target, growth, decay, reenable_target));
            }
        } else {
            if let Some(slot) = w.occupation.state_compliance.get_mut(i) {
                *slot = 0;
            }
            if let Some(slot) = w.occupation.state_compliance_growth_remainder.get_mut(i) {
                *slot = 0;
            }
            if let Some(slot) = w.occupation.state_resistance.get_mut(i) {
                *slot = 0;
            }
        }
        if !resists {
            if let Some(slot) = w.occupation.state_resistance.get_mut(i) {
                *slot = 0;
            }
            if let Some(slot) = w.occupation.state_resistance_boost.get_mut(i) {
                *slot = 0;
            }
            if let Some(slot) = w.occupation.state_resistance_target.get_mut(i) {
                *slot = 0;
            }
        }
    }
    spread_resistance(w, host);
    schedule_occupation_thresholds(w, host);
}

/// Daily resistance activity (`common/resistance_activity`): a resisting
/// state has a chance, rising with its resistance, of an act of sabotage;
/// its garrison stops all but `resistance_activity_min_garrison_penetrate`
/// of them in proportion to its strength. The act is one of the actions
/// the state can suffer, picked by the data's weights: factories, docks,
/// air bases and infrastructure lose a fraction of a level (a whole
/// level once it adds up), a resource loses output for 180 days. The
/// occupier's `targeted_sabotage_*` variables (set by operations) raise
/// the weights and the damage and are used up as they do.
/// Damages building `kind` of state `i` (0 military, 1 civilian, 2 infrastructure, 3 dockyard,
/// 4 air base) by `hundredths` of a level. Fractions add up per state and kind; each whole level
/// takes one off (factories count as damaged, to be repaired; infrastructure goes from the
/// best-connected province).
pub fn damage_state_building(w: &mut World, host: &dyn crate::PoliticsOccupationHost, i: usize, kind: usize, hundredths: u32) {
    const MIL: usize = 0;
    const CIV: usize = 1;
    const INFRA: usize = 2;
    const DOCK: usize = 3;
    const AIR: usize = 4;
    let slot = i * 5 + kind;
    let mut acc = w.resources.state_sabotage.get(slot).copied().unwrap_or(0) as u32 + hundredths;
    while acc >= 100 {
        acc -= 100;
        match kind {
            MIL if w.buildings.state_mil.get(i).copied().unwrap_or(0) > 0 => {
                if let Some(s) = w.buildings.state_mil.get_mut(i) {
                    *s -= 1;
                }
                if let Some(s) = w.buildings.state_mil_damage.get_mut(i) {
                    *s += 1;
                }
            }
            CIV if w.buildings.state_civ.get(i).copied().unwrap_or(0) > 0 => {
                if let Some(s) = w.buildings.state_civ.get_mut(i) {
                    *s -= 1;
                }
                if let Some(s) = w.buildings.state_civ_damage.get_mut(i) {
                    *s += 1;
                }
            }
            DOCK if w.buildings.state_dock.get(i).copied().unwrap_or(0) > 0 => {
                host.damage_nuclear_building(w, i, 0, BuildingKind::Dockyard, 1)
            }
            AIR if w.buildings.state_air_base.get(i).copied().unwrap_or(0) > 0 => {
                host.damage_nuclear_building(w, i, 0, BuildingKind::AirBase, 1)
            }
            INFRA => {
                // The best-connected province of the state loses a level.
                if let Some(state) = w.st.states.get(i)
                    && let Some(&p) = state
                        .provinces
                        .iter()
                        .max_by_key(|&&p| (w.buildings.infra_eff.get(p as usize).copied().unwrap_or(0), std::cmp::Reverse(p)))
                    && w.buildings.infra_eff.get(p as usize).copied().unwrap_or(0) > 0
                {
                    if let Some(s) = w.buildings.infra_damage.get_mut(p as usize) {
                        *s += 1;
                    }
                    host.refresh_infra_at(w, p as usize);
                }
            }
            _ => {}
        }
    }
    if let Some(s) = w.resources.state_sabotage.get_mut(slot) {
        *s = aoww_types::cast::to_u16(acc.min(u16::MAX as u32));
    }
}

pub use aoww_world::shared_reads::occupation_law_for;

pub fn garrison_loss_settlement_valid(w: &World) -> bool {
    w.occupation.garrison_last_loss_day.is_none_or(|day| day > 0 && day % 30 == 0 && day <= w.day)
}

pub fn state_garrison_loss_settlement(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.item(&mut w.occupation.garrison_last_loss_day);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "garrison loss settlement");
    if !garrison_loss_settlement_valid(w) {
        b.fail("invalid garrison loss settlement");
    }
}

pub fn tick_resistance_activity(world: &mut World, host: &dyn PoliticsHost) {
    const MIL: usize = 0;
    const CIV: usize = 1;
    const INFRA: usize = 2;
    const DOCK: usize = 3;
    const AIR: usize = 4;
    #[derive(Clone, Copy, PartialEq)]
    enum Act {
        Building(usize),
        Resource(usize),
    }
    let day = world.day;
    world.resources.resource_sabotage.retain(|r| r.until > day);
    let chance_at_max = world.st.defines.resistance_activity_chance_at_max as f64;
    let min_penetrate = world.st.defines.resistance_activity_min_garrison_penetrate as f64;
    for i in 0..world.st.states.len() {
        let resistance = world.occupation.state_resistance.get(i).copied().unwrap_or(0);
        if resistance == 0 {
            continue;
        }
        let Some(state) = world.st.states.get(i) else { continue };
        let occupier = world.controller.get(state.capital as usize).copied().unwrap_or(aoww_types::CountryId::NONE);
        if !host.resists(world, i, CountryId(occupier.raw())) {
            continue;
        }
        let chance = (resistance as f64 / 10_000.0
            * chance_at_max
            * (1.0 + host.geographic_state_modifier(world, i, "resistance_activity")).max(0.0))
        .clamp(0.0, 1.0);
        let roll = |purpose: u64| rng::unit(Stream::Occupation, &[u64::from(day), i as u64, u64::from(occupier.raw()), purpose]);
        if roll(0) >= chance {
            continue;
        }
        // Engine rule: `resistance_garrison_penetration_chance` lets that
        // share of the acts the garrison would stop through.
        let garrison = world.occupation.state_garrison_coverage.get(i).copied().unwrap_or(0) as f64 / 1000.0;
        let penetrate = (occupation_threshold_modifier(world, host, i, "resistance_garrison_penetration_chance") as f64).clamp(0.0, 1.0);
        if roll(1) >= (1.0 - garrison * (1.0 - penetrate)).max(min_penetrate) {
            continue;
        }
        let original = aoww_world::inspection::resisting_country(world, i);
        let law = world.st.occupation_laws.laws.get(occupation_law_for(world, occupier.raw(), original) as usize).map(|l| l.id.as_str());
        let (harsh, forced) = (law == Some("harsh_quotas_occupation"), law == Some("forced_labor_occupation"));
        let var =
            |w: &World, name: &str| w.script_vars.country_vars.get(occupier.index()).and_then(|m| m.get(name)).copied().unwrap_or(0.0);
        let (industry, infra_var, resources_var) = (
            var(world, "targeted_sabotage_industry"),
            var(world, "targeted_sabotage_infrastructure"),
            var(world, "targeted_sabotage_resources"),
        );
        let has_infra = state.provinces.iter().any(|&p| world.buildings.infra_eff.get(p as usize).copied().unwrap_or(0) > 0);
        let mut options: Vec<(Act, f64)> = Vec::new();
        let industrial = 1.0 + if industry > 0.0 { 4.0 } else { 0.0 } - if harsh { 0.25 } else { 0.0 };
        if world.buildings.state_mil.get(i).copied().unwrap_or(0) > 0 {
            options.push((Act::Building(MIL), industrial));
        }
        if world.buildings.state_civ.get(i).copied().unwrap_or(0) > 0 {
            options.push((Act::Building(CIV), industrial));
        }
        if has_infra {
            options.push((Act::Building(INFRA), 1.0 + if infra_var > 0.0 { 4.0 } else { 0.0 }));
        }
        if world.buildings.state_dock.get(i).copied().unwrap_or(0) > 0 {
            options.push((Act::Building(DOCK), 1.0));
        }
        if world.buildings.state_air_base.get(i).copied().unwrap_or(0) > 0 {
            options.push((Act::Building(AIR), 1.0));
        }
        let deposits = host.state_resource_deposits(world, i);
        for (r, &dep) in deposits.iter().enumerate() {
            if dep > 0 {
                options.push((Act::Resource(r), 1.0 + if resources_var > 0.0 { 4.0 } else { 0.0 } - if forced { 0.25 } else { 0.0 }));
            }
        }
        let total: f64 = options.iter().map(|o| o.1).sum();
        if total <= 0.0 {
            continue;
        }
        let mut pick = roll(2) * total;
        let Some(&(act, _)) = options
            .iter()
            .find(|o| {
                pick -= o.1;
                pick < 0.0
            })
            .or(options.last())
        else {
            continue;
        };
        let use_var = |w: &mut World, name: &str| {
            if let Some(vars) = w.script_vars.country_vars.get_mut(occupier.index()) {
                *vars.entry(name.to_owned()).or_default() -= 1.0;
            }
        };
        match act {
            Act::Building(kind) => {
                let hundredths = match kind {
                    MIL | CIV if industry > 0.0 => {
                        use_var(world, "targeted_sabotage_industry");
                        50
                    }
                    INFRA if infra_var > 0.0 => {
                        use_var(world, "targeted_sabotage_infrastructure");
                        100
                    }
                    INFRA => 50,
                    _ => 25,
                };
                let factor = if matches!(kind, MIL | CIV | DOCK) {
                    (1.0 + host.geographic_state_modifier(world, i, "local_factory_sabotage")).max(0.0)
                } else {
                    1.0
                };
                damage_state_building(
                    world,
                    host,
                    i,
                    kind,
                    aoww_types::cast::f64_to_u32((hundredths as f64 * factor).round().clamp(0.0, u32::MAX as f64)),
                );
            }
            Act::Resource(r) => {
                let mut amount = 12;
                if resources_var > 0.0 {
                    use_var(world, "targeted_sabotage_resources");
                    amount += 8;
                }
                let days = if forced { 135 } else { 180 };
                // A new cut replaces the old one on the same resource.
                world.resources.resource_sabotage.retain(|c| !(c.state as usize == i && c.res as usize == r));
                world.resources.resource_sabotage.push(ResourceSabotage {
                    state: aoww_types::cast::to_u32(i),
                    res: aoww_types::cast::to_u8(r),
                    amount,
                    until: day + days,
                });
            }
        }
    }
}

/// Control goes back to a province's owner once its holder is no longer at war with it: a
/// white peace or a truce ends the occupation (vanilla's status quo), and an ally that frees a
/// friendly province hands it back. The former holder's divisions standing on land handed back
/// to a country outside its faction, without military access, go to their own capital.
pub fn return_control(w: &mut World, host: &dyn crate::PoliticsOccupationHost) {
    let mut returned: Vec<(u32, u16, u16)> = Vec::new();
    for p in 0..w.controller.len() {
        let Some(&holder) = w.controller.get(p) else { continue };
        if holder == NONE {
            continue;
        }
        let Some(s) = state_of_province(w, aoww_types::cast::to_u32(p)) else { continue };
        let Some(&owner) = w.state_owner.get(s) else { continue };
        if owner == NONE
            || owner == holder
            || !w.alive.get(owner.index()).copied().unwrap_or(false)
            || w.wars.at_war(holder.raw(), owner.raw())
        {
            continue;
        }
        if let Some(slot) = split_control(w).0.controller.get_mut(p) {
            *slot = owner;
        }
        returned.push((aoww_types::cast::to_u32(p), holder.raw(), owner.raw()));
    }
    if returned.is_empty() {
        return;
    }
    host.reconcile_captured_army_leaders(w);
    // Which divisions go home reads only diplomacy, capitals and controllers, which the moves
    // below leave alone, so they are found first and moved after, in the same order.
    let mut going_home = Vec::new();
    for (k, d) in w.divisions.iter().enumerate() {
        let Some(&(_, holder, owner)) = returned.iter().find(|&&(p, holder, _)| p == d.loc && holder == d.owner) else { continue };
        let welcome = w
            .diplomacy
            .factions
            .leader
            .get(holder as usize)
            .copied()
            .flatten()
            .is_some_and(|l| w.diplomacy.factions.leader.get(owner as usize).copied().flatten() == Some(l))
            || w.diplomacy.military_access.contains(&(owner, holder));
        let home = w.capital.get(holder as usize).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX));
        if welcome || home == u32::MAX || w.controller.get(home.index()).copied() != Some(aoww_types::CountryId(holder)) {
            continue;
        }
        going_home.push((k, home));
    }
    let divisions = split_forces(w).0.divisions;
    for (k, home) in going_home {
        let Some(d) = divisions.get_mut(k) else { continue };
        d.loc = home.raw();
        d.next = NO_HOP;
        d.order = NO_HOP;
        d.progress_m = 0;
    }
}

pub fn spread_resistance(w: &mut World, host: &dyn crate::PoliticsOccupationHost) {
    let ratio = w.st.defines.resistance_ratio_diff_to_spread.clamp(0.0, 1.0);
    if ratio <= 0.0 {
        return;
    }

    // Read one snapshot and write each destination once. The strongest
    // adjacent state of the same occupier supplies the spread this day.
    let before = w.occupation.state_resistance.clone();
    let mut after = before.clone();
    for i in 0..w.st.states.len() {
        let Some(&occupier) = w.occupation.state_compliance_owner.get(i) else {
            continue;
        };
        if !host.resists(w, i, CountryId(occupier)) {
            continue;
        }
        let current_raw = before.get(i).copied().unwrap_or(0);
        let current = current_raw as i32;
        let strongest_neighbor =
            w.st.state_neighbors
                .get(i)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&j| {
                    let ji = j.index();
                    w.occupation.state_compliance_owner.get(ji).copied() == Some(occupier) && host.resists(w, ji, CountryId(occupier))
                })
                .filter_map(|j| before.get(j.index()).copied())
                .max()
                .unwrap_or(current_raw) as i32;
        if strongest_neighbor > current {
            let spread = aoww_types::cast::f64_to_i32(f64::from(((strongest_neighbor - current) as f32 * ratio).round()));
            if let Some(slot) = after.get_mut(i) {
                *slot = aoww_types::cast::to_u16((current + spread).clamp(0, 10_000));
            }
        }
    }
    w.occupation.state_resistance = after;
}

/// The occupation law's `required_garrison_factor` plus the active
/// thresholds' for the state.
fn required_garrison_factor(w: &World, host: &dyn PoliticsHost, state: usize, law: Option<&OccupationLaw>) -> f32 {
    law.map_or(0.0, |l| l.required_garrison_factor) + occupation_threshold_modifier(w, host, state, "required_garrison_factor")
}

pub fn refresh_garrisons(w: &mut World, host: &dyn PoliticsHost) {
    let nc = w.st.n_countries;
    if w.day > 0 && w.day.is_multiple_of(30) && w.occupation.garrison_last_loss_day != Some(w.day) {
        let mut exposure = vec![0f32; nc];
        let mut count = vec![0u32; nc];
        for (i, state) in w.st.states.iter().enumerate() {
            let c = w.controller.get(state.capital as usize).copied().unwrap_or(aoww_types::CountryId::NONE);
            let original = aoww_world::inspection::resisting_country(w, i);
            if !host.resists(w, i, c) || c.index() >= nc {
                continue;
            }
            let law = w.st.occupation_laws.laws.get(occupation_law_for(w, c.raw(), original) as usize);
            if let Some(exp) = exposure.get_mut(c.index()) {
                *exp += w.occupation.state_resistance.get(i).copied().unwrap_or(0) as f32 / 10_000.0
                    * (1.0
                        + law.map_or(0.0, |l| l.resistance_damage_to_garrison)
                        + occupation_threshold_modifier(w, host, i, "resistance_damage_to_garrison")
                        + aoww_types::cast::f64_to_f32(host.direct_state_occupied_modifier(
                            w,
                            i,
                            "resistance_damage_to_garrison_on_our_occupied_states",
                        )))
                    .max(0.1);
            }
            if let Some(cnt) = count.get_mut(c.index()) {
                *cnt += 1;
            }
        }
        for c in 0..nc {
            let c_count = count.get(c).copied().unwrap_or(0);
            if c_count == 0 {
                continue;
            }
            let pressure = exposure.get(c).copied().unwrap_or(0.0) / c_count as f32;
            let template_id = w.occupation.garrison_template.get(c).copied().unwrap_or(0) as usize;
            let hardness = w
                .countries
                .template_combat
                .get(c)
                .and_then(|templates| templates.get(template_id))
                .copied()
                .flatten()
                .map_or(0.0, |combat| combat.profile.hardness);
            let hardness_cap = w.st.defines.maximum_garrison_hardness_when_attacked.clamp(0.0, 1.0);
            let loss_factor = 1.0 - hardness.clamp(0.0, hardness_cap);
            if let Some(mp) = w.occupation.garrison_manpower.get_mut(c) {
                let manpower_loss = aoww_types::cast::f64_to_i64(f64::from(
                    (*mp as f32 * w.st.defines.garrison_manpower_lost_by_attack * pressure * loss_factor).round(),
                ));
                *mp -= manpower_loss.min(*mp);
            }
            for k in 0..KINDS {
                let eq = w.occupation.garrison_equipment.get(c).and_then(|row| row.get(k)).copied().unwrap_or(0);
                let loss = aoww_types::cast::f64_to_i64(f64::from(
                    (eq as f32 * w.st.defines.garrison_equipment_lost_by_attack * pressure * loss_factor).round(),
                ));
                let lost = loss.min(eq);
                host.garrison_take_lots(w, CountryId(aoww_types::cast::to_u16(c)), k, eq, lost);
                if let Some(slot) = w.occupation.garrison_equipment.get_mut(c).and_then(|row| row.get_mut(k)) {
                    *slot -= lost;
                }
            }
        }
        // Only actual reservations create a persisted settlement; empty old
        // worlds preserve their legacy checksum and writer behavior.
        if count.iter().any(|&n| n > 0) {
            w.occupation.garrison_last_loss_day = Some(w.day);
        }
    }
    let mut need_manpower = vec![0i64; nc];
    let mut need_equipment = vec![[0i64; KINDS]; nc];
    let mut state_needs = vec![0i64; w.st.states.len()];
    let mut state_admitted = vec![false; w.st.states.len()];
    // The garrison template's manpower and equipment, worked out once per occupier.
    let mut template_costs: Vec<Option<(i64, [i64; KINDS])>> = vec![None; nc];
    for (i, state) in w.st.states.iter().enumerate() {
        let occupier = w.controller.get(state.capital as usize).copied().unwrap_or(aoww_types::CountryId::NONE);
        let original = aoww_world::inspection::resisting_country(w, i);
        if !host.resists(w, i, occupier) || occupier.index() >= nc {
            continue;
        }
        if let Some(admitted) = state_admitted.get_mut(i) {
            *admitted = true;
        }
        let c = occupier.index();
        let garrison_template = w.occupation.garrison_template.get(c).copied().unwrap_or(0);
        let Some(template) = w.training_state.templates.get(c).and_then(|ts| ts.get(garrison_template as usize)) else {
            continue;
        };
        // Military police (and their upgrades) multiply the suppression of the garrison division.
        let combat = w.countries.template_combat.get(c).and_then(|ts| ts.get(garrison_template as usize)).copied().flatten();
        let suppression =
            combat.map_or_else(|| template.suppression_from(&w.st.unit_data), |t| t.suppression * (1.0 + t.support.suppression).max(0.0));
        // A zero-suppression template cannot garrison; leave coverage zero and
        // release any previously committed resources instead of dividing by zero.
        if suppression <= 0.0 {
            continue;
        }
        // NResistance: 0.75 suppression per resistance point, with the
        // resistance value clamped to 10..50 for garrison demand.
        let resistance = (w.occupation.state_resistance_target.get(i).copied().unwrap_or(0) as f32 / 100.0).clamp(10.0, 50.0);
        let law = w.st.occupation_laws.laws.get(occupation_law_for(w, occupier.raw(), original) as usize);
        let factor = (1.0 + required_garrison_factor(w, host, i, law)).max(0.0);
        let divisions = resistance * 0.75 * factor / suppression;
        let Some(cost_slot) = template_costs.get_mut(c) else { continue };
        let &mut (template_manpower, equipment) =
            cost_slot.get_or_insert_with(|| (template.manpower_cost_from(&w.st.unit_data), template.equipment_costs_from(&w.st.unit_data)));
        let manpower = aoww_types::cast::f64_to_i64(f64::from((template_manpower as f32 * divisions).ceil()));
        if let Some(sn) = state_needs.get_mut(i) {
            *sn = manpower;
        }
        if let Some(nm) = need_manpower.get_mut(c) {
            *nm += manpower;
        }
        if let Some(ne) = need_equipment.get_mut(c) {
            for (dst, &src) in ne.iter_mut().zip(equipment.iter()) {
                *dst += aoww_types::cast::f64_to_i64(f64::from((src as f32 * divisions).ceil()));
            }
        }
    }
    for c in 0..nc {
        let wanted = need_manpower.get(c).copied().unwrap_or(0);
        if let (Some(committed), Some(pool_mp)) = (w.occupation.garrison_manpower.get_mut(c), w.pools.manpower_mut(c)) {
            if *committed > wanted {
                *pool_mp += *committed - wanted;
                *committed = wanted;
            } else {
                let sent = (wanted - *committed).min((*pool_mp).max(0));
                *pool_mp -= sent;
                *committed += sent;
            }
        }
        let garrison_template = w.occupation.garrison_template.get(c).copied().unwrap_or(0);
        let cid = CountryId(aoww_types::cast::to_u16(c));
        for k in 0..KINDS {
            let wanted = need_equipment.get(c).and_then(|row| row.get(k)).copied().unwrap_or(0);
            let committed = w.occupation.garrison_equipment.get(c).and_then(|row| row.get(k)).copied().unwrap_or(0);
            if committed > wanted {
                let stockpile = w.equipment.stockpiles.get(c).and_then(|row| row.get(k)).copied().unwrap_or(0);
                let returned = (committed - wanted).min(i64::MAX - stockpile.max(0));
                host.garrison_return_lots(w, cid, k, committed, returned);
                if let Some(slot) = w.equipment.stock_row_mut(c).and_then(|row| row.get_mut(k)) {
                    *slot += returned;
                }
                if let Some(slot) = w.occupation.garrison_equipment.get_mut(c).and_then(|row| row.get_mut(k)) {
                    *slot -= returned;
                }
            } else {
                let want = wanted - committed;
                let sent = host.garrison_draw_template_equipment(w, cid, garrison_template, k, want);
                if let Some(slot) = w.occupation.garrison_equipment.get_mut(c).and_then(|row| row.get_mut(k)) {
                    *slot += sent;
                }
            }
        }
    }
    for (i, state) in w.st.states.iter().enumerate() {
        let c = w.controller.get(state.capital as usize).copied().unwrap_or(aoww_types::CountryId::NONE);
        let original = aoww_world::inspection::resisting_country(w, i);
        if c == NONE || !state_admitted.get(i).copied().unwrap_or(false) {
            if let Some(slot) = w.occupation.state_garrison_coverage.get_mut(i) {
                *slot = 0;
            }
            continue;
        }
        if state_needs.get(i).copied().unwrap_or(0) == 0 {
            let law = w.st.occupation_laws.laws.get(occupation_law_for(w, c.raw(), original) as usize);
            let cov = if required_garrison_factor(w, host, i, law) <= -1.0 { 1000 } else { 0 };
            if let Some(slot) = w.occupation.state_garrison_coverage.get_mut(i) {
                *slot = cov;
            }
            continue;
        }
        let ci = c.index();
        let mp = w.occupation.garrison_manpower.get(ci).copied().unwrap_or(0);
        let need_mp = need_manpower.get(ci).copied().unwrap_or(0);
        let mut ratio = (mp * 1000 / need_mp.max(1)).clamp(0, 1000);
        if let (Some(eq_row), Some(need_row)) = (w.occupation.garrison_equipment.get(ci), need_equipment.get(ci)) {
            for (&eq, &need) in eq_row.iter().zip(need_row.iter()) {
                if need > 0 {
                    ratio = ratio.min((eq * 1000 / need).clamp(0, 1000));
                }
            }
        }
        if let Some(slot) = w.occupation.state_garrison_coverage.get_mut(i) {
            *slot = aoww_types::cast::to_u16(ratio);
        }
    }
}
