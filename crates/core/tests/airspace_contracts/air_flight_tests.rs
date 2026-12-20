//! Goal 20/21: flight costs, hostile landings, hourly penalties and lasting allied supply.
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::ParaDrop;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_sim_land::combat;
use aoww_sim_naval_air::air_transport;
use aoww_world::state::air_transport::AirSupplyDrop;
use std::sync::Arc;

fn fixture() -> (World, u32, u32) {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.pools.fuel.fill(100_000);
    w.experience.command_power.fill(10_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let st = Arc::make_mut(&mut w.st);
    st.num_air_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    Arc::make_mut(&mut st.unit_data).sub_units.insert(
        "paratrooper".into(),
        aoww_core::units_data::SubUnit {
            name: "paratrooper".into(),
            manpower: 2_000,
            weight: 1.0,
            can_be_parachuted: true,
            supply_consumption: 1.0,
            max_strength: 25.0,
            max_organisation: 60.0,
            default_morale: 0.3,
            combat_width: 2.0,
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    let mut template = DivisionTemplate { name: "Airborne".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[0].push(template);
    let tid = (w.training_state.templates[0].len() - 1) as u8;
    let mut division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 4, DivisionKind::Infantry, tid);
    division.strength = FULL;
    division.org = FULL;
    let division_id = division.id;
    w.divisions.push(division);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(0));
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 100);
    wing.days_in_zone = 30;
    wing.mission_efficiency = 100;
    wing.target_zone = Some(0);
    let wing_id = wing.id;
    w.air.wings.push(wing);
    w.pools.transports[0] = 100;
    (w, wing_id, division_id)
}

use aoww_core::testkit::decode_world as decode;
use aoww_core::testkit::encode_world as encode;
use aoww_core::testkit::scenarios::advance_airborne_flights;
use aoww_core::testkit::scenarios::prospective_airborne_flight;
use aoww_core::testkit::scenarios::reconcile_forces;
use aoww_core::testkit::scenarios::state_air_transport;
use aoww_core::testkit::scenarios::transport_command_power_cost;
use aoww_core::testkit::scenarios::transport_fuel_cost;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;

#[test]
fn air_supply_activation_cp_is_atomic_and_repeated_orders_are_free() {
    let (mut w, wing, _) = fixture();
    let order = Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
        owner: CountryId(0),
        wing_id: wing,
        mission: AirMission::AirSupply,
        target_zone: Some(0),
    });
    let cost = transport_command_power_cost(&w, 100, air_transport::AIR_SUPPLY_MISSION_INDEX);
    assert_eq!(cost, 500, "100 planes * .05 command power, stored in hundredths");
    w.experience.command_power[0] = cost - 1;
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::apply(&mut w, &order);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "cannot partly debit or start an unaffordable mission");
    w.experience.command_power[0] = 2 * cost;
    aoww_core::testkit::scenarios::apply(&mut w, &order);
    assert_eq!(w.experience.command_power[0], cost);
    let started = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::apply(&mut w, &order);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), started, "the same active mission is not created twice");
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: wing,
            mission: AirMission::None,
            target_zone: None,
        }),
    );
    aoww_core::testkit::scenarios::apply(&mut w, &order);
    assert_eq!(w.experience.command_power[0], 0, "restarting a stopped mission creates a new mission");
}

#[test]
fn air_paradrop_costs_gate_preview_and_charge_only_the_actual_flight() {
    let (mut w, _, division) = fixture();
    let plan = aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap();
    assert_eq!(plan.planes_needed, 45, "this synthetic template weighs 1.0 times the native 45-plane coefficient");
    let fuel = prospective_airborne_flight(&w, CountryId(0), division, 4, &plan).unwrap().fuel_paid;
    assert!(fuel > 0, "the fixture has a nonzero physical outbound and return route");
    w.pools.fuel[0] = fuel - 1;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap_err().to_string(), "空降任务燃油不足");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.pools.fuel[0] = fuel;
    w.experience.command_power[0] = 0;
    let xp = w.air.experience[0];
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(w.pools.fuel[0], 0);
    assert_eq!(w.experience.command_power[0], 0, "the actual PARADROP define is zero");
    assert_eq!(w.air.experience[0], xp, "reservation is not a departure");
    let flight = w.air.airborne_runtime.flights[0].clone();
    assert_eq!(flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed).sum::<u32>(), 45);
    let hoisted = aoww_core::sim::nuclear_strikes::military_hour(&w) + 1;
    advance_airborne_flights(&mut w, hoisted);
    assert_eq!(w.air.experience[0] - xp, 94, "45 actually needed takeoffs * .03 * native .7, stored in hundredths");
    assert_eq!(w.experience.branch_experience_carry[0][1], 5_000, "the remaining half hundredth is saved");
    assert!(w.logistics.transit.transport_sorties.is_empty(), "physical airborne flights have their own saved budget");
}

#[test]
fn air_nonzero_modded_paradrop_cp_is_not_confused_with_supply_cost() {
    let (mut w, _, division) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_mission_command_power_costs[6] = 0.1;
    // 0.1 × the 45 planes that fly.
    w.experience.command_power[0] = 449;
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.experience.command_power[0] = 450;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(w.experience.command_power[0], 0);
}

#[test]
fn air_hostile_landing_fights_before_control_changes_and_restores_after_save() {
    let (mut w, _, division) = fixture();
    let target = 8;
    w.wars.declare(0, 1);
    assert_eq!(w.controller[target], 1);
    let mut defender = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), target as u32, DivisionKind::Infantry, 0);
    defender.org = FULL;
    defender.strength = FULL;
    let defender_id = defender.id;
    w.divisions.push(defender);
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, target as u32).is_ok(),
        "defenders are a battle, not a forbidden destination"
    );
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: target as u32 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: target as u32 }),
    );
    assert_eq!(w.controller[target], 1, "dropping cannot preempt the battle");
    assert!(w.logistics.transit.paradrops.is_empty(), "reserving a flight does not teleport the division");
    assert!(division_in_airborne_transit(&w, division));
    let bytes = encode(&w).unwrap();
    let (mut loaded, _, _) = fixture();
    decode(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.air.airborne_runtime, w.air.airborne_runtime);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    reconcile_forces(&mut w);
    reconcile_forces(&mut loaded);
    aoww_core::testkit::steps::hours(&mut w);
    aoww_core::testkit::steps::hours(&mut loaded);
    assert_eq!(
        aoww_core::sim::world_day::checksum(&loaded),
        aoww_core::sim::world_day::checksum(&w),
        "contested landings continue deterministically"
    );
    let airborne = w.divisions.iter().find(|d| d.id == division).unwrap();
    let defender = w.divisions.iter().find(|d| d.id == defender_id).unwrap();
    assert!(airborne.org < 400 || airborne.strength < FULL, "the defenders fire at the landing troops");
    assert!(defender.org < FULL || defender.strength < FULL, "the landing troops fire at the defenders");
}

#[test]
fn air_landing_captures_an_undefended_province_and_defeated_paras_retreat() {
    let (mut w, _, division) = fixture();
    w.wars.declare(0, 1);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
    );
    assert_eq!(w.controller[8], 1);
    reconcile_forces(&mut w);
    aoww_core::testkit::steps::hours(&mut w);
    assert_eq!(w.controller[8], 0, "an unopposed landing captures in the combat phase");

    let (mut w, _, division) = fixture();
    w.wars.declare(0, 1);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
    );
    for hour in 0..24 {
        w.event_queue.script_military_hour = Some(hour);
        advance_airborne_flights(&mut w, hour);
        if !division_in_airborne_transit(&w, division) {
            break;
        }
    }
    w.event_queue.script_military_hour = None;
    w.divisions.iter_mut().find(|d| d.id == division).unwrap().org = 0;
    reconcile_forces(&mut w);
    aoww_core::testkit::steps::hours(&mut w);
    let d = w.divisions.iter().find(|d| d.id == division).unwrap();
    assert_eq!(w.controller[8], 1, "a defeated drop cannot take the province");
    assert!(d.strength == 0 || d.loc != 8, "defeated landing troops must retreat or be destroyed");
}

fn move_hour(w: &World, d: &mut Division, drops: &[ParaDrop], hour: u32) {
    aoww_core::testkit::scenarios::move_one_with_airborne_modifiers(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &w.combat.incoming,
        &w.logistics.supply_ratio,
        &w.combat.field,
        &w.combat.order_fields,
        &w.logistics.rail_connected,
        &w.wars,
        &w.pools.fighters,
        &w.pools.fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        &[],
        (0, 0),
        false,
        d,
        None,
        &[],
        drops,
        hour,
    );
}

#[test]
fn air_hourly_org_penalty_precedes_capping_and_expires_exactly() {
    let (mut w, _, division) = fixture();
    w.supply.fill(1_000);
    w.logistics.supply_ratio.fill(1_000);
    let mut plain = *w.divisions.iter().find(|d| d.id == division).unwrap();
    plain.org = 400;
    let mut penalized = plain;
    let drop = ParaDrop { division, drop_day: 0, drop_hour: 0, org_mark: 400, target: NO_HOP, supply_grace_until_hour: 0 };
    move_hour(&w, &mut plain, &[], 119);
    move_hour(&w, &mut penalized, &[drop], 119);
    assert_eq!(penalized.org - 400, ((plain.org - 400) as f32 * 0.2).round() as i32);
    let mut expired = *w.divisions.iter().find(|d| d.id == division).unwrap();
    expired.org = 400;
    move_hour(&w, &mut expired, &[drop], 120);
    assert_eq!(expired.org, plain.org, "120h is the first normal recovery hour");
    assert!(drop.combat_penalty_active_at_hour(47, &w.st.defines));
    assert!(!drop.combat_penalty_active_at_hour(48, &w.st.defines));
    let mut capped = penalized;
    capped.org = FULL - 1;
    move_hour(&w, &mut capped, &[drop], 1);
    assert!(capped.org >= FULL - 1 && capped.org <= FULL);
}

#[test]
fn air_supply_stock_lasts_168h_without_flying_again_or_following_units() {
    let (mut w, wing, division) = fixture();
    w.air.wings[0].mission = AirMission::AirSupply;
    w.supply.fill(0);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    let capacity = w.air.supply_drops.clone();
    assert_eq!(capacity.iter().map(|d| d.supply).sum::<i32>(), 100);
    assert_eq!(capacity[0].expires_hour, 168);
    assert!(capacity[0].active(167) && !capacity[0].active(168));
    let fuel = w.pools.fuel[0];
    w.supply.fill(0);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.pools.fuel[0], fuel);
    assert_eq!(w.air.supply_drops, capacity, "recalculation cannot create another daily cargo");
    w.air.wings.retain(|w| w.id != wing);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.day = 6;
    w.supply.fill(0);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert!(w.supply[4] > 0, "a destroyed or disbanded wing leaves delivered cargo in place");
    w.divisions.iter_mut().find(|d| d.id == division).unwrap().loc = 5;
    w.supply.fill(0);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[5], 0, "a stored province drop does not follow a marching division");
    w.day = 7;
    w.supply.fill(0);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert!(w.air.supply_drops.is_empty());
    assert_eq!(w.supply[4], 0);
}

#[test]
fn air_supply_prioritizes_unmet_need_per_unit_and_can_feed_allies() {
    let (mut w, _, own) = fixture();
    w.diplomacy.factions.leader.fill(Some(0));
    w.air.wings[0].mission = AirMission::AirSupply;
    w.air.wings[0].count = 3;
    // The lone allied division lacks far more per unit than the two own
    // divisions sharing province 4. Its province must receive this tiny flight.
    w.divisions.iter_mut().find(|d| d.id == own).unwrap().strength = FULL / 10;
    let mut own2 = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 4, DivisionKind::Infantry, 0);
    own2.strength = FULL / 10;
    w.divisions.push(own2);
    let allied = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), 8, DivisionKind::Infantry, 0);
    w.divisions.push(allied);
    w.supply.fill(0);
    let own_need: i32 = w.divisions.iter().filter(|d| d.loc == 4).map(|d| combat::supply_need(&w.countries.template_combat, d)).sum();
    w.supply[4] = own_need - 10;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[8], 3);
    assert_eq!(w.supply[4], own_need - 10);
    assert_eq!(w.air.supply_drops[0].province, 8);
    w.diplomacy.factions.leader[1] = None;
    w.air.wings[0].mission = AirMission::None;
    w.supply.fill(0);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[8], 0, "a former ally cannot use the provider's delivered capacity");
}

#[test]
fn air_fuel_shortage_limits_supply_sorties_and_order_does_not_change_result() {
    let (mut w, _, _) = fixture();
    w.air.wings[0].mission = AirMission::AirSupply;
    w.pools.fuel[0] = 7;
    let mut other = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 100);
    other.mission = AirMission::AirSupply;
    other.target_zone = Some(0);
    other.days_in_zone = 30;
    other.mission_efficiency = 100;
    w.air.wings.push(other);
    w.pools.transports[0] = 200;
    let mut reversed = w.clone();
    reversed.air.wings.reverse();
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut reversed);
    assert_eq!(w.logistics.transit.transport_sorties.iter().map(|s| s.sorties).sum::<u32>(), 20);
    assert_eq!(w.pools.fuel[0], 0);
    assert_eq!(w.logistics.transit.transport_sorties, reversed.logistics.transit.transport_sorties);
    assert_eq!(w.air.supply_drops, reversed.air.supply_drops);
}

#[test]
fn air_invalid_persistent_drop_and_contested_old_write_are_rejected() {
    let (mut w, _, division) = fixture();
    for invalid in 0..6 {
        let mut drop = AirSupplyDrop { wing: 0, owner: 0, province: 4, dropped_hour: 0, expires_hour: 168, supply: 100 };
        match invalid {
            0 => drop.owner = u16::MAX,
            1 => drop.province = u32::MAX,
            2 => drop.province = 0,
            3 => drop.supply = -1,
            4 => drop.dropped_hour = 1,
            _ => drop.expires_hour = 0,
        }
        w.air.supply_drops = vec![drop];
        assert!(encode(&w).unwrap_err().contains("persistent air supply"));
        // Encode only this raw section without the World validator so the
        // reader is also exercised against hostile bytes.
        let mut raw = Bin::writer();
        raw.header(&mut Header::default());
        raw.vec(&mut w.air.supply_drops.clone());
        let mut reader = Bin::reader(raw.written().unwrap());
        reader.header(&mut Header::default());
        let (mut loaded, _, _) = fixture();
        state_air_transport(&mut loaded, &mut reader);
        assert!(reader.done().unwrap_err().to_string().contains("persistent air supply"));
    }
    w.air.supply_drops.clear();
    w.wars.declare(0, 1);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
    );
    assert!(!w.air.airborne_runtime.flights.is_empty());
    assert!(encode(&w).is_ok());
}

#[test]
fn air_thread_counts_preserve_transport_and_contested_combat() {
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let (mut w, _, division) = fixture();
            w.wars.declare(0, 1);
            let defender = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), 8, DivisionKind::Infantry, 0);
            w.divisions.push(defender);
            aoww_core::testkit::assert_statecraft_matches_preview(
                &w,
                &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
            );
            aoww_core::testkit::scenarios::apply(
                &mut w,
                &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 8 }),
            );
            reconcile_forces(&mut w);
            aoww_core::testkit::steps::hours(&mut w);
            aoww_core::sim::world_day::checksum(&w)
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary original mission tables")]
fn air_real_data_original_costs_lifetime_priority_and_paradrop_scale() {
    let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &data.defines;
    assert_eq!(d.air_mission_command_power_costs[6], 0.0);
    assert_eq!(d.air_mission_command_power_costs[10], 0.05);
    assert_eq!(d.air_mission_fuel_costs[6], 1.0);
    assert_eq!(d.air_mission_fuel_costs[10], 1.0);
    assert_eq!(d.air_fuel_cost_mult, 0.35);
    assert_eq!(d.transport_plane_fuel, 1.0);
    assert_eq!(d.air_supply_expiration_hours, 168);
    assert_eq!(d.air_supply_priority_factor, 100.0);
    assert_eq!(d.air_paradrop_experience_scale, 0.03);
    assert!(
        d.air_mission_command_power_costs.len() > 15 && d.air_mission_fuel_costs.len() > 15,
        "retain the original tail, including repeated zero entries"
    );
    assert_eq!(transport_fuel_cost(&w, 100, air_transport::PARADROP_MISSION_INDEX), 35);
}
