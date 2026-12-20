//! Deterministic hourly land batches.
use super::{
    BattleView, HOURS_PER_DAY, ReserveView, View, World, air_support_cache, atomic_slices, combat, hot_profile, hourly, land_tactics,
};

use aoww_sim_land::{combat_phase, movement_phase};
#[path = "world_hourly/commit.rs"]
mod commit;
#[path = "world_hourly/prep.rs"]
mod prep;

fn check_lengths(expected: usize, buffers: &[(&str, usize)]) -> Result<(), String> {
    for &(name, actual) in buffers {
        if actual != expected {
            return Err(format!("hourly land batch: {name} length {actual}, expected {expected}"));
        }
    }
    Ok(())
}

/// Check persistent province buffers before preparation writes to them. Roster
/// scratch is resized by prepare_batch and checked separately after that step.
pub(super) fn check_province_buffers(w: &World) -> Result<(), String> {
    let n = w.st.map.num_provinces();
    let c = &w.combat;
    let [a, b] = &c.advance;
    check_lengths(
        n,
        &[
            ("controller", w.controller.len()),
            ("controller_alt", c.controller_alt.len()),
            ("advance[0]", a.len()),
            ("advance[1]", b.len()),
            ("supply", w.supply.len()),
            ("supply_ratio", w.logistics.supply_ratio.len()),
            ("rail_connected", w.logistics.rail_connected.len()),
            ("field", c.field.len()),
            ("coastal_forts", w.buildings.coastal_forts.len()),
            ("land_forts", w.buildings.land_forts.len()),
            ("land_fort_damage", w.buildings.land_fort_damage.len()),
            ("prov_str", c.prov_str.len()),
            ("prov_def", c.prov_def.len()),
            ("prov_divs", c.prov_divs.len()),
            ("prov_divs_next", c.prov_divs_next.len()),
            ("prov_entrench", c.prov_entrench.len()),
            ("pressure", c.pressure.len()),
            ("incoming", c.incoming.len()),
            ("front", c.front.len()),
            ("in_front", c.in_front.len()),
        ],
    )?;
    if c.front_len > n {
        return Err(format!("hourly land batch: front_len {} exceeds capacity {n}", c.front_len));
    }
    Ok(())
}

/// Runs a contiguous batch of hourly sub-steps sequentially in two phases per hour:
///
/// 1. Combat on front provinces, reading this hour's controller buffer and
///    writing the other one (double-buffered, so no separate apply step),
///    plus copying the division counts into next hour's buffer.
/// 2. Extending the front around provinces captured in phase 1, then settling
///    division movement and damage; idle divisions (not moving, not under
///    attack, fully organised) are skipped.
///
/// Both controller buffers stay identical outside the front: only front
/// provinces can change, every front province is rewritten every hour, and
/// the front list only grows during a day.
pub fn hours_batch(
    w: &mut World,
    start_hour: u32,
    count: u32,
    ledger: &mut hourly::LandDayLedger,
    air_cache: &mut air_support_cache::AirSupportCache,
) -> Result<(), String> {
    if count == 0 || start_hour.saturating_add(count) > HOURS_PER_DAY {
        return Err(format!("invalid hourly batch: start={start_hour}, count={count}"));
    }
    check_province_buffers(w)?;
    let batch_profile_details = hot_profile::runtime_enabled();
    let mut prep = prep::prepare_batch(w, start_hour, ledger, air_cache, batch_profile_details)?;

    let batch_profile = batch_profile_details.then(|| hot_profile::named("hours batch team run"));
    let today = w.day;
    let n = w.controller.len();
    let c = &w.combat;
    check_lengths(n + 1, &[("div_start", c.div_start.len()), ("div_fill", c.div_fill.len())])?;
    check_lengths(n, &[("active_battles", prep.active_battles.len()), ("next_active_battles", prep.next_active_battles.len())])?;
    check_lengths(
        w.divisions.len(),
        &[
            ("div_list", c.div_list.len()),
            ("dmg_org", c.dmg_org.len()),
            ("dmg_str", c.dmg_str.len()),
            ("division_fuel", prep.division_fuel.len()),
            ("issued_equipment", prep.issued_equipment.len()),
            ("airborne_mask", prep.airborne_mask.len()),
            ("sea_targets", prep.sea_targets.len()),
            ("landing_permitted", prep.landing_permitted.len()),
            ("fought_hour", prep.fought_hour.len()),
            ("sea_mask", prep.sea_mask.len()),
            ("engaged", prep.engaged.len()),
            ("previous_front", prep.previous_front.len()),
            ("attrition_hours", prep.attrition_hours.len()),
            ("combat_hours", prep.combat_hours.len()),
            ("equipment_hours", prep.equipment_hours.len()),
            ("named_equipment_hours", prep.named_equipment_hours.len()),
            ("fought_day", prep.fought_day.len()),
            ("lost_day", prep.lost_day.len()),
        ],
    )?;
    // The land index excludes airborne transit even on days with no ships at sea.
    let transport_empty = w.logistics.transit.sailings.is_empty() && w.air.airborne_runtime.flights.is_empty();
    let st = &*prep.st_handle;
    let phase = batch_profile_details.then(|| hot_profile::named("hours batch tactic environment"));
    {
        let (land, read) = aoww_sim_land::world_view::split_hourly(w);
        let tactic_env = (prep.has_front && !land.divisions.is_empty()).then(|| {
            land_tactics::TacticEnvironment::from_world_view(read.tactic_world_view(), &*land.divisions, read.preferred_tactics())
        });
        let aoww_sim_land::world_view::LandRead {
            infra,
            state_cores,
            state_claims,
            supply,
            supply_ratio,
            field,
            orders,
            rail,
            wars,
            country_mods,
            cas,
            weather,
            coastal_forts,
            prov_entrench,
            templates,
            template_combat: tc,
            zone_air_superiority,
            // Wings are assessed before hours() and only mutated after the batch loop.
            air_wings,
            ..
        } = read;
        let unit_medals_awarded = &read.people.unit_medals_awarded;
        let medal_defs = &read.st.unit_medals.medals;
        let (soft_attack, defense) = (&prep.soft_attack[..], &prep.defense[..]);
        let named_combat = &*prep.named_combat;
        let fought_hour = atomic_slices::atomic_u32(&mut prep.fought_hour);
        let aoww_sim_land::world_view::LandMut {
            divisions,
            controller: ctl_a,
            controller_alt: ctl_b,
            tactic_states,
            land_forts: land_forts_buf,
            land_fort_damage: fort_damage_buf,
            div_start,
            div_list,
            div_fill,
            dmg_org,
            dmg_str,
            dmg_carry,
            prov_divs,
            prov_str,
            prov_def,
            pressure,
            incoming,
            in_front,
            front,
            advance,
        } = land;
        let dmg_org = atomic_slices::atomic_i32(dmg_org);
        let dmg_str = atomic_slices::atomic_i32(dmg_str);
        let [adv_a, adv_b] = advance;
        use std::sync::atomic::Ordering::Relaxed;

        // Templates and unit data are fixed for the whole batch: one shared
        // manpower table serves every movement chunk of every hour.
        let movement_manpower = movement_phase::TemplateManpower::new(templates, &st.unit_data);
        drop(phase);
        for hour in 0..count as usize {
            let (cur, nxt): (&Vec<aoww_types::CountryId>, &mut Vec<aoww_types::CountryId>) =
                if hour % 2 == 0 { (&*ctl_a, &mut *ctl_b) } else { (&*ctl_b, &mut *ctl_a) };
            // Advance orders: written (atomic min) in this hour's phase 1, read in
            // its phase 2, cleared in the next hour's phase 1 as the other buffer.
            let (adv_cur, adv_old): (&mut Vec<u32>, &mut Vec<u32>) =
                if hour % 2 == 0 { (&mut *adv_a, &mut *adv_b) } else { (&mut *adv_b, &mut *adv_a) };
            let phase = batch_profile_details.then(|| hot_profile::named("hours batch front battles"));
            let fl = prep.front_len.load(Relaxed);

            if fl > 0 {
                combat_phase::rebuild_division_index_if_moved(
                    transport_empty,
                    &prep.divs_moved,
                    divisions,
                    &prep.sea_mask,
                    div_start,
                    div_list,
                    div_fill,
                );

                // Phase 1: combat on the front (items 0..fl).
                // `divisions` and the index are read-only here; `cur` is read while `nxt` is written.
                let view = View {
                    st,
                    wars,
                    controller: cur,
                    prov_def,
                    soft_attack,
                    defense,
                    cas,
                    weather,
                    land_forts: land_forts_buf,
                    coastal_forts,
                    prov_entrench,
                    zone_air_superiority,
                    air_wings,
                };
                let naval_shore_penalty =
                    (!prep.naval_shore.sources.is_empty()).then_some(crate::sim::land_host::CoreNavalShorePenalty(&prep.naval_shore));
                combat_phase::run_combat_phase(
                    &view,
                    front.get(..fl).ok_or_else(|| format!("hourly land batch: front_len {fl} exceeds capacity {n}"))?,
                    div_start,
                    start_hour + aoww_types::cast::to_u32(hour),
                    combat_phase::CombatPhaseOut {
                        peace: &prep.peace_combat_credit,
                        intel: &prep.land_intel_credit,
                        cas: &prep.cas_requests,
                        tactic_states,
                        next_active_battles: &mut prep.next_active_battles,
                        landing_permitted: &mut prep.landing_permitted,
                        nxt,
                        pressure,
                        incoming,
                        fort_siege: &mut prep.fort_siege_hours,
                        peace_capture_credit: &prep.peace_capture_credit,
                        captured: &mut prep.captured,
                        adv_cur,
                    },
                    &|jobs, receipts| {
                        let bt = BattleView {
                            peace_credit: Some(&receipts.peace),
                            intel_credit: Some(&receipts.intel),
                            targeted_combat: &prep.targeted_combat,
                            extras: combat::CombatExtras {
                                fort_effectiveness: &prep.fort_effectiveness,
                                naval_shore: naval_shore_penalty.as_ref().map(|p| p as &dyn combat::NavalShorePenalty),
                                air_superiority_modifiers: &prep.air_superiority_modifiers,
                                unit_fuel: &prep.division_fuel,
                                exiles: &prep.exile_fighters,
                                state_cores,
                                state_claims,
                                unit_medals: unit_medals_awarded,
                                medal_defs,
                                province_defence: &prep.province_defence,
                                country_mods,
                                aircraft_support: None,
                                aircraft_night_support: None,
                                landing_modifiers: &prep.landing_modifiers,
                                volunteer_belligerents: &prep.volunteer_belligerents,
                                ability_combat: &prep.ability_combat,
                                reinforcement_modifiers: &prep.reinforcement_modifiers,
                                cas_requests: Some(&receipts.cas),
                                cas_damage_reduction: &prep.cas_damage_reduction,
                            },
                            active_ciphers: &prep.active_ciphers,
                            paradrops: &prep.paradrops,
                            day: today,
                            landings: &prep.landings,
                            hour: today * 24 + start_hour + aoww_types::cast::to_u32(hour),
                            divisions,
                            div_start,
                            div_list,
                            tc,
                            named_combat,
                            orders,
                            dmg_org,
                            dmg_str,
                            reserve: Some(ReserveView {
                                engaged: &prep.engaged,
                                fought: fought_hour,
                                previous_front: &prep.previous_front,
                                active_battles: &prep.active_battles,
                            }),
                        };
                        combat_phase::resolve_front(
                            &crate::sim::land_host::CORE_LAND_HOST,
                            &view,
                            &bt,
                            jobs,
                            &prep.sea_arrivals,
                            &prep.sea_mask,
                            &prep.sea_passage,
                            tactic_env.as_ref(),
                            &mut receipts.landings,
                        );
                    },
                );
            }

            // Phase 2: settle CAS requests, grow the front and clear old advance orders, then move divisions.
            drop(phase);
            let phase = batch_profile_details.then(|| hot_profile::named("hours batch front settlement"));
            combat_phase::settle_cas_phase(
                st,
                today * 24 + start_hour + aoww_types::cast::to_u32(hour),
                &prep.cas_sources,
                &prep.cas_requests,
                &prep.cas_aa_exposures,
                &prep.land_intel_credit,
                &prep.peace_combat_credit,
                divisions,
                &prep.volunteer_belligerents,
                dmg_str,
                dmg_org,
                &mut prep.cas_receipts,
            );
            combat_phase::update_forts_and_front(
                st,
                wars,
                hour,
                fl,
                nxt,
                adv_old,
                &mut prep.adv_written,
                land_forts_buf,
                fort_damage_buf,
                &mut prep.captured,
                in_front,
                front,
                &prep.front_len,
            );
            drop(phase);
            let phase = batch_profile_details.then(|| hot_profile::named("hours batch movement"));
            let move_inputs = combat::MoveInputs {
                st,
                infra,
                controller: nxt,
                supply,
                incoming,
                supply_ratio,
                field,
                orders,
                rail,
                wars,
                weather,
                templates,
                passage: &prep.passage,
                province_speed: &prep.province_speed,
                paradrops: &prep.paradrops,
                zone_air_superiority,
                penalties: &prep.controller_penalties,
            };
            movement_phase::run_movement_phase(
                &movement_phase::MovementEnv {
                    host: &crate::sim::land_host::CORE_LAND_HOST,
                    move_inputs: &move_inputs,
                    today,
                    start_hour,
                    hour,
                    advance: adv_cur,
                    airborne_mask: &prep.airborne_mask,
                    issued_equipment: &prep.issued_equipment,
                    templates,
                    tc,
                    named_combat,
                    ability_combat: &prep.ability_combat,
                    sea_targets: &prep.sea_targets,
                    sea_arrivals: &prep.sea_arrivals,
                    landing_permitted: &prep.landing_permitted,
                    ability_march: &prep.ability_march,
                    province_attrition: &prep.province_attrition,
                    controller_penalties: &prep.controller_penalties,
                    division_fuel: &prep.division_fuel,
                    volunteer_belligerents: &prep.volunteer_belligerents,
                    hq_speed: &prep.hq_speed,
                    country_mods,
                    unit_medals_awarded,
                    medal_defs,
                    manpower: &movement_manpower,
                },
                divisions,
                &mut movement_phase::MovementState {
                    at_sea: &mut prep.sea_mask,
                    fought_hour,
                    engaged: &mut prep.engaged,
                    previous_front: &mut prep.previous_front,
                    fought_day: &mut prep.fought_day,
                    combat_hours: &mut prep.combat_hours,
                    named_equipment_hours: &mut prep.named_equipment_hours,
                    equipment_hours: &mut prep.equipment_hours,
                    attrition_hours: &mut prep.attrition_hours,
                    dmg_org,
                    dmg_str,
                    dmg_carry,
                    combat_manpower: &mut prep.combat_manpower,
                    lost_day: &mut prep.lost_day,
                    land_equipment_losses: &mut prep.land_equipment_losses,
                    trickle_rows: &mut prep.trickle_rows,
                    prov_str,
                    prov_def,
                    prov_divs,
                    divs_moved: &prep.divs_moved,
                    land_retreat_credit: &prep.land_retreat_credit,
                    hq_deaths: &mut prep.hq_deaths,
                },
            );
            // Reserve admission reads the previous hour's battles, just like the
            // per-division engagements above. The last mask goes to commit.
            drop(phase);
            std::mem::swap(&mut prep.active_battles, &mut prep.next_active_battles);
            if hour + 1 < count as usize {
                prep.next_active_battles.fill(0);
            }
        }
    }
    drop(batch_profile);
    commit::commit_hourly_batch(w, start_hour, count, ledger, prep, batch_profile_details);
    Ok(())
}
