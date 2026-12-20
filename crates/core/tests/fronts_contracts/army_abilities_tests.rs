//! v160 active commanders, paid scopes, real preparation and independent AA.
//! All assertions await the final integration run; estimates are isolated here.
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::ArmyAbilityScope;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivProfile;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NO_SLOT;
use aoww_core::sim::NONE;
use aoww_core::sim::TemplateCombat;
use aoww_core::sim::TransportSortie;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::army_abilities::next_army_ability_change;
use aoww_core::testkit::scenarios::ability_combat_snapshot;
use aoww_core::testkit::scenarios::ability_march_snapshot;
use aoww_core::testkit::scenarios::ability_values_by_division;
use aoww_core::testkit::scenarios::activate_army_ability;
use aoww_core::testkit::scenarios::advance_air_invasion_preparation;
use aoww_core::testkit::scenarios::advance_airborne_flights;
use aoww_core::testkit::scenarios::apply_province_attrition;
use aoww_core::testkit::scenarios::army_abilities_valid;
use aoww_core::testkit::scenarios::army_ability_has_ready_hq;
use aoww_core::testkit::scenarios::army_ability_planning_speed_for_day;
use aoww_core::testkit::scenarios::cancel_army_ability;
use aoww_core::testkit::scenarios::capture_army_leader;
use aoww_core::testkit::scenarios::character_scope_trigger;
use aoww_core::testkit::scenarios::charge_toggle_army_abilities;
use aoww_core::testkit::scenarios::convoy_route_open;
use aoww_core::testkit::scenarios::deploy_army_hq;
#[cfg(test)]
use aoww_core::testkit::scenarios::land_reinforcement_modifiers;
use aoww_core::testkit::scenarios::paradrop_modifiers;
use aoww_core::testkit::scenarios::reconcile_army_abilities;
use aoww_core::testkit::scenarios::settle_ability_war_support;
use aoww_core::testkit::scenarios::settle_combat_fort_damage;
use aoww_core::testkit::scenarios::state_army_abilities;
use aoww_core::testkit::scenarios::transport_flight_batches;
use aoww_core::testkit::scenarios::unit_leader_has_ability;
use aoww_core::testkit::steps::new_wing;
use aoww_data::army_ability_data;
use aoww_sim_land::combat;
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;
use aoww_sim_naval_air::transport_planes::paradrop_static_aa;
use std::sync::Arc;

pub(super) fn fixture() -> (World, ArmyAbilityScope, ArmyAbilityScope, u32) {
    aoww_core::testkit::army_ability_world()
}

fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_army_abilities(w, &mut b);
    b.written().map_err(String::from)
}
fn ability_script(text: &str) -> aoww_core::pdx::Script {
    aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default())
}
fn install_rotating_reserves(w: &mut World) {
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
    catalog.traits.entry("actual_unlock".into()).or_default().enabled_abilities.insert("rotating_reserves".into());
    catalog.abilities.insert(
        "rotating_reserves".into(),
        army_ability_data::ArmyAbilityDef {
            name: "ABILITY_ROTATING_RESERVES".into(),
            allowed: ability_script("is_border_war = no"),
            cost: 0.12,
            duration: 168,
            requires_deployed_hq: true,
            modifiers: [("land_reinforce_rate".into(), 0.06)].into(),
            ..Default::default()
        },
    );
}
fn install_extra_medics(w: &mut World) {
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
    catalog.traits.entry("actual_unlock".into()).or_default().enabled_abilities.insert("extra_medics".into());
    catalog.abilities.insert(
        "extra_medics".into(),
        army_ability_data::ArmyAbilityDef {
            name: "ABILITY_EXTRA_MEDICS".into(),
            allowed: ability_script("is_leading_army_group = no is_border_war = no"),
            cost: 0.22,
            duration: 336,
            requires_deployed_hq: true,
            modifiers: [("casualty_trickleback".into(), 0.04)].into(),
            ..Default::default()
        },
    );
}
fn rotating_reserves_battle_fixture() -> (World, ArmyAbilityScope, u32, u32, u32, usize) {
    let (mut w, scope, hq_template, held_id) = aoww_core::testkit::hq::fixture();
    install_rotating_reserves(&mut w);
    w.wars.declare(0, 1);
    let hoisted = w.capital[0].raw();
    deploy_army_hq(&mut w, CountryId(0), scope, hq_template, hoisted).unwrap();
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    let p = w
        .controller
        .iter()
        .enumerate()
        .find_map(|(p, &owner)| {
            (owner == 1 && w.st.land[p])
                .then(|| {
                    w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == 0 && w.st.land[q as usize]).map(|&q| (q, p as u32))
                })
                .flatten()
        })
        .expect("synthetic map has an adjacent enemy land province");
    let (from, target) = p;
    let original = *w.divisions.iter().find(|d| d.id == held_id).unwrap();
    let template = original.template_id;
    let mut held = original;
    held.loc = from;
    held.next = target;
    held.order = NO_HOP;
    held.order_slot = NO_SLOT;
    held.manual = true;
    held.org = FULL;
    held.strength = FULL;
    *w.divisions.iter_mut().find(|d| d.id == held_id).unwrap() = held;
    let mut reserve = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), from, DivisionKind::Infantry, template);
    reserve.army = scope.id() as u16;
    reserve.next = target;
    reserve.order = NO_HOP;
    reserve.order_slot = NO_SLOT;
    reserve.manual = true;
    reserve.org = FULL;
    reserve.strength = FULL;
    let reserve_id = reserve.id;
    w.divisions.push(reserve);
    let army = w.army_command.armies.iter_mut().find(|a| a.owner == 0 && a.id == scope.id()).unwrap();
    army.divisions.push(reserve_id);
    army.divisions.sort_unstable();
    let mut defender = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), target, DivisionKind::Infantry, 0);
    defender.next = NO_HOP;
    defender.order = NO_HOP;
    defender.order_slot = NO_SLOT;
    defender.manual = true;
    defender.org = FULL;
    defender.strength = FULL;
    let defender_id = defender.id;
    w.divisions.push(defender);
    let combat = TemplateCombat {
        profile: DivProfile { width: 20.0, ..DivProfile::fallback(DivisionKind::Infantry) },
        attack: 100,
        defense: 100,
        armor: 0,
        piercing: 4,
        anti_air_attack: 0.0,
        terrain_attack: [0; 8],
        terrain_defense: [0; 8],
        terrain_movement: [0.0; 8],
        amphibious_attack: 0.0,
        amphibious_defense: 0.0,
        support: Default::default(),
        special: Default::default(),
        morale: 0.0,
        entrenchment: 0.0,
        speed_factor: 1.0,
        initiative: 0.0,
        suppression: 0.0,
        reliability: 1.0,
        is_special_forces: false,
        is_marine: false,
    };
    w.countries.template_combat[0][template as usize] = Some(combat);
    w.countries.template_combat[1][0] = Some(combat);
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defs.reinforce_chance = 0.02;
    defs.speed_reinforcement_bonus = 0.0;
    defs.army_initiative_reinforce_factor = 0.0;
    w.army_command.front_line = vec![held_id, defender_id];
    w.army_command.front_line.sort_unstable();
    w.army_command.land_reserve_front = vec![(held_id, target), (defender_id, target)];
    w.army_command.land_reserve_front.sort_unstable();
    w.army_command.land_reserve_battles = vec![target];
    w.combat.in_front.fill(false);
    w.combat.in_front[target as usize] = true;
    w.combat.front[0] = target;
    w.combat.front_len = 1;
    (w, scope, held_id, reserve_id, defender_id, target as usize)
}
fn extra_medics_at_sea_fixture() -> (World, ArmyAbilityScope, u32, u32) {
    let (mut w, scope, held, reserve, defender, _) = rotating_reserves_battle_fixture();
    install_extra_medics(&mut w);
    let (source, target) = (1 + 3 * 12 + 4, 1 + 3 * 12 + 6);
    {
        let st = Arc::make_mut(&mut w.st);
        st.num_sea_zones = 1;
        st.prov_sea_zone.fill(0);
        let map = Arc::make_mut(&mut st.map);
        for y in 0..6 {
            let p = 1 + y * 12 + 5;
            map.defs[p].kind = aoww_core::map::ProvKind::Sea;
            map.defs[p].coastal = false;
        }
        map.defs[source].coastal = true;
        map.defs[target].coastal = true;
    }
    let held_div = w.divisions.iter_mut().find(|d| d.id == held).unwrap();
    held_div.loc = source as u32;
    held_div.next = target as u32;
    w.divisions.retain(|d| d.id != reserve && d.id != defender);
    w.army_command.armies.iter_mut().find(|a| a.owner == 0 && a.id == scope.id()).unwrap().divisions.retain(|&id| id != reserve);
    let mut defender_ids = Vec::new();
    for _ in 0..4 {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), target as u32, DivisionKind::Infantry, 0);
        d.next = NO_HOP;
        d.order = NO_HOP;
        d.order_slot = NO_SLOT;
        d.manual = true;
        d.org = FULL;
        d.strength = FULL;
        defender_ids.push(d.id);
        w.divisions.push(d);
    }
    w.army_command.front_line = std::iter::once(held).chain(defender_ids.iter().copied()).collect();
    w.army_command.front_line.sort_unstable();
    w.army_command.land_reserve_front =
        std::iter::once((held, target as u32)).chain(defender_ids.iter().map(|&id| (id, target as u32))).collect();
    w.army_command.land_reserve_front.sort_unstable();
    w.army_command.land_reserve_battles = vec![target as u32];
    w.combat.in_front.fill(false);
    w.combat.in_front[target] = true;
    w.combat.front[0] = target as u32;
    w.combat.front_len = 1;
    let voyage = aoww_core::sim::Sailing { division: held, owner: 0, target: target as u32, arrive_day: w.day, convoys: 10 };
    let route =
        aoww_core::sea_route::find(&w.st.map, &[source as u32], &[target as u32]).expect("the synthetic sea lane connects the coast");
    assert!(convoy_route_open(&w, CountryId(0), &route, true));
    w.logistics.transit.sailings.push(voyage);
    w.naval.sailing_routes.insert(held, route);
    (w, scope, held, defender)
}
fn returned_manpower_units(w: &World, owner: usize) -> i128 {
    w.pools.manpower[owner] as i128 * FULL as i128 * 1000 + w.countries.trickle_carry[owner] as i128
}
fn full_roundtrip(w: &World) -> World {
    let mut file = Bin::writer();
    file.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut file);
    let mut resumed = w.clone();
    resumed.army_command.army_ability_activations.clear();
    aoww_core::testkit::decode_world(&mut resumed, file.written().unwrap()).unwrap();
    resumed
}
/// The reinforcement draw of `aoww-sim-land`'s front line, for a division owned by country 0.
fn rotating_reserves_roll(day: u32, hour: u32, division: u32, province: usize) -> f64 {
    let keys = [u64::from(day), u64::from(day * 24 + hour), province as u64, u64::from(division), 0];
    aoww_types::rng::unit(aoww_types::rng::Stream::LandReinforce, &keys)
}
fn rotating_reserves_roll_slot(days: std::ops::Range<u32>, division: u32, province: usize) -> (u32, u32) {
    days.flat_map(|day| (0..24).map(move |hour| (day, hour)))
        .find(|&(day, hour)| {
            let roll = rotating_reserves_roll(day, hour, division, province);
            roll > 0.02 && roll < 0.08
        })
        .expect("deterministic hourly reserve roll lies between base and ability-adjusted chance")
}
fn rotating_reserves_batch(w: &mut World, hour: u32, threads: usize) {
    hourly_batch(w, hour, 1, threads);
}
fn hourly_batch(w: &mut World, hour: u32, count: u32, threads: usize) {
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        aoww_core::testkit::scenarios::land_batch(w, hour, count);
    });
}
fn hostile_target(w: &mut World) -> u32 {
    let target = w.capital[1];
    w.wars.declare(0, 1);
    w.buildings.state_anti_air.fill(0);
    let state = aoww_core::sim::world_map_state::state_of_province(w, target.raw()).unwrap();
    w.buildings.state_anti_air[state] = 1;
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defs.air_aa_plane_damage_chance = 1.0;
    defs.air_aa_plane_damage_factor = 0.2;
    defs.parachute_penalty_randomness = 0.0;
    defs.paradrop_air_superiority_ratio = 0.0;
    target.raw()
}
struct PhysicalDrop {
    flight: aoww_world::state::airborne_flight::AirborneFlight,
    departed: u32,
    survived: u32,
    disruption: u32,
}
impl PhysicalDrop {
    fn lost(&self) -> u32 {
        self.departed - self.survived
    }
}
fn drop(w: &mut World, division: u32, target: u32) -> PhysicalDrop {
    assert!(aoww_core::sim::paradrop::paradrop_plan(w, CountryId(0), division, target).is_ok());
    aoww_core::testkit::scenarios::apply(
        w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target }),
    );
    assert!(division_in_airborne_transit(w, division));
    for hour in 1..=64 {
        w.day = hour / 24;
        w.event_queue.script_military_hour = Some(hour as u64);
        advance_airborne_flights(w, hour as u64);
        if !division_in_airborne_transit(w, division) {
            break;
        }
    }
    w.event_queue.script_military_hour = None;
    assert!(w.logistics.transit.transport_sorties.is_empty(), "physical airborne missions do not manufacture legacy daily receipts");
    assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().loc, target);
    let flight = w.air.airborne_runtime.flights.iter().find(|f| f.division == division).unwrap().clone();
    assert!(flight.arrived);
    assert_eq!(flight.target, target);
    assert_eq!(flight.wings.len(), 1, "this fixture has one real lift wing");
    let departed = flight.wings.iter().flat_map(|a| &a.batches).map(|b| b.departed).sum();
    let survived = flight.wings.iter().flat_map(|a| &a.batches).map(|b| b.survived).sum();
    let disruption = flight.wings[0].disruption;
    PhysicalDrop { flight, departed, survived, disruption }
}

#[test]
fn staff_office_is_generic_paid_actual_scope_and_integrates_partial_days() {
    let (mut w, army, _, id) = fixture();
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
    catalog.abilities.insert(
        "staff_office_plan".into(),
        army_ability_data::ArmyAbilityDef {
            name: "ABILITY_STAFF_OFFICE_PLAN".into(),
            cost: 0.12,
            duration: 168,
            modifiers: [("planning_speed".into(), 4.0)].into(),
            ..Default::default()
        },
    );
    let general = w.army_command.armies.iter().find(|a| a.id == army.id()).unwrap().general.unwrap();
    assert!(unit_leader_has_ability(&w, general, "staff_office_plan"), "no trait enable is required by the generic ability");
    w.event_queue.script_military_hour = Some(12);
    let before = w.experience.command_power[0];
    activate_army_ability(&mut w, CountryId(0), army, "staff_office_plan").unwrap();
    assert_eq!(before - w.experience.command_power[0], 36, "three battalions each pay .12 CP");
    let d = *w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(army_ability_planning_speed_for_day(&w, &d, 0), 2.0);
    assert_eq!(army_ability_planning_speed_for_day(&w, &d, 1), 4.0);
    assert_eq!(army_ability_planning_speed_for_day(&w, &d, 7), 2.0);
    assert_eq!(army_ability_planning_speed_for_day(&w, &d, 8), 0.0);
}

#[test]
fn paid_supported_combat_ability_expires_and_unresolved_native_damage_rejects_without_spending() {
    let (mut w, army, _, id) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).abilities.insert(
        "force_attack".into(),
        army_ability_data::ArmyAbilityDef {
            name: "ABILITY_FORCE_ATTACK".into(),
            cost: 0.1,
            duration: 8,
            modifiers: [("offence".into(), 0.2), ("org_damage_multiplier".into(), -1.0), ("str_damage_multiplier".into(), 0.6)].into(),
            ..Default::default()
        },
    );
    let before = w.experience.command_power[0];
    activate_army_ability(&mut w, CountryId(0), army, "force_attack").unwrap();
    assert_eq!(w.experience.command_power[0], before - 30);
    let snapshot = ability_combat_snapshot(&w, 7);
    let effects = snapshot.iter().find(|r| r.0 == id).unwrap().1;
    assert_eq!(effects.org_damage, -1.0);
    assert_eq!(effects.str_damage, 0.6);
    assert!(ability_combat_snapshot(&w, 8).is_empty(), "the real activation deadline removes combat effects");
    let (mut unresolved, army, _, _) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut unresolved.st).border_war_traits).abilities.insert(
        "force_attack".into(),
        army_ability_data::ArmyAbilityDef {
            name: "ABILITY_FORCE_ATTACK".into(),
            cost: 0.1,
            duration: 8,
            modifiers: [("war_support_reduction_on_damage".into(), 0.2)].into(),
            unsupported_modifiers: vec!["war_support_reduction_on_damage".into()],
            ..Default::default()
        },
    );
    let before = aoww_core::testkit::world_bytes(&unresolved);
    assert!(activate_army_ability(&mut unresolved, CountryId(0), army, "force_attack").is_err());
    assert_eq!(
        aoww_core::testkit::world_bytes(&unresolved),
        before,
        "unsupported native effects never silently spend CP or grant an incomplete ability"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn native_abilities_preserve_cost_hours_unlock_and_personal_status() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let catalog = &w.st.border_war_traits;
    let glider = &catalog.abilities["glider_planes"];
    assert_eq!((glider.cost, glider.duration, glider.cooldown), (0.1, 168, 0));
    assert_eq!(
        (
            glider.modifiers["paratrooper_weight_factor"],
            glider.modifiers["paradrop_organization_factor"],
            glider.modifiers["paratrooper_aa_defense"]
        ),
        (-0.1, 2.0, 0.5)
    );
    assert!(catalog.traits["paratrooper"].enabled_abilities.contains("glider_planes"));
    assert_eq!(catalog.traits["wounded"].personal_modifiers["cannot_use_abilities"], 1.0);
    assert_eq!(catalog.abilities["faster_naval_invasion_planning"].modifiers["naval_invasion_prep_speed"], 0.5);
    let medics = &catalog.abilities["extra_medics"];
    assert_eq!((medics.cost, medics.duration), (0.22, 336));
    assert!(medics.requires_deployed_hq && medics.runtime_supported("extra_medics"));
    assert_eq!(medics.modifiers["casualty_trickleback"], 0.04);
    assert!(catalog.abilities["force_attack"].runtime_supported("force_attack"), "war support damage now has an engine rule");
    // Engine rules (docs/land.md#ability-modifiers): newly consumed keys and a lone supply_units.
    for id in ["deeper_dig_in", "extra_suplies", "CHI_force_attack_no_entrenchment_loss", "jap_last_stand", "last_stand"] {
        assert!(catalog.abilities[id].runtime_supported(id), "{id} activates");
    }
    assert_eq!(catalog.abilities["extra_suplies"].supply_hours, 168);
    for id in ["probing_attack", "front_overrun", "defense_in_depth", "makeshift_bridges", "siege_artillery"] {
        assert!(catalog.abilities[id].runtime_supported(id), "{id} activates (toggle or terrain block)");
    }
    assert!(catalog.abilities["probing_attack"].is_toggle() && !catalog.abilities["last_stand"].is_toggle());
    assert_eq!(catalog.abilities["makeshift_bridges"].modifiers["river_attack"], 0.2);
    assert_eq!(catalog.abilities["siege_artillery"].modifiers["fort_attack"], 0.2);
    let rotating = &catalog.abilities["rotating_reserves"];
    assert!(rotating.runtime_supported("rotating_reserves"));
    assert!(rotating.requires_deployed_hq);
    assert_eq!(rotating.modifiers["land_reinforce_rate"], 0.06);
}

#[test]
fn extra_medics_requires_a_ready_army_hq_and_snapshots_paid_timed_scope_strength() {
    let (mut w, scope, hq_template, division) = aoww_core::testkit::hq::fixture();
    install_extra_medics(&mut w);
    let group = ArmyAbilityScope::Group(w.army_command.army_groups[0].id);
    assert!(
        aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), group, "extra_medics").is_err(),
        "native allowed scope excludes an army-group marshal"
    );
    let marshal = w.army_command.army_groups[0].marshal.unwrap();
    let definition = &w.st.border_war_traits.abilities["extra_medics"];
    assert_eq!(
        character_scope_trigger(&w, &definition.allowed, 0, marshal),
        Some(false),
        "the native leading-army-group predicate itself rejects the marshal"
    );
    let before = aoww_core::testkit::world_bytes(&w);
    let cp = w.experience.command_power[0];
    assert!(activate_army_ability(&mut w, CountryId(0), scope, "extra_medics").unwrap_err().to_string().contains("ready HQ"));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(w.experience.command_power[0], cp);
    let hoisted = w.capital[0].raw();
    deploy_army_hq(&mut w, CountryId(0), scope, hq_template, hoisted).unwrap();
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    assert!(army_ability_has_ready_hq(&w, CountryId(0), scope, 72));
    let expected_cost = aoww_core::sim::army_abilities::army_ability_cost(&w, CountryId(0), scope, "extra_medics").unwrap();
    assert_eq!(expected_cost, 110, "the HQ has two actual battalions and remains part of the paid command scope");
    assert!(activate_army_ability(&mut w, CountryId(0), scope, "extra_medics").is_ok());
    assert_eq!(cp - w.experience.command_power[0], expected_cost, "all actual command battalions pay the native .22 command-power cost");
    let rate = |w: &World, hour| ability_combat_snapshot(w, hour).into_iter().find(|r| r.0 == division).map(|r| r.1.casualty_trickleback);
    assert_eq!(rate(&w, 71), None);
    assert_eq!(rate(&w, 72), Some(0.04));
    assert_eq!(rate(&w, 407), Some(0.04));
    assert_eq!(rate(&w, 408), None);
    let mut scaled = w.clone();
    let st = Arc::make_mut(&mut scaled.st);
    st.installed_dlcs.insert("Thunder at Our Gates".into());
    Arc::make_mut(&mut st.defines).army_hq.no_hq_ability = 0.5;
    assert_eq!(rate(&scaled, 72), Some(0.02), "the medical modifier uses the same live HQ ability scaling as other modifiers");
    let __cap = w.capital[0].raw();
    let __tmpl = w.divisions[0].template_id;
    let mut late = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), __cap, DivisionKind::Infantry, __tmpl);
    late.strength = FULL;
    late.army = scope.id() as u16;
    let late_id = late.id;
    w.divisions.push(late);
    w.army_command.armies.iter_mut().find(|a| a.id == scope.id()).unwrap().divisions.push(late_id);
    assert!((rate(&w, 72).unwrap() - 0.025).abs() < 1e-7, "the five paid battalions are diluted by a later three-battalion member");
    w.divisions.iter_mut().find(|d| d.id == late_id).unwrap().army = NONE;
    w.army_command.armies.iter_mut().find(|a| a.id == scope.id()).unwrap().divisions.retain(|&id| id != late_id);
    assert_eq!(rate(&w, 72), Some(0.04), "leaving members do not permanently dilute the original paid scope");

    w.event_queue.script_military_hour = None;
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut resumed = w.clone();
    resumed.army_command.army_ability_activations.clear();
    aoww_core::testkit::decode_world(&mut resumed, bytes).unwrap();
    assert!(army_abilities_valid(&resumed));
    assert_eq!(rate(&resumed, 72), Some(0.04));
    assert_eq!(rate(&resumed, 408), None);
}

#[test]
fn extra_medics_returns_manpower_in_actual_hourly_battle_and_survives_threads_and_save() {
    let (mut active, scope, held, _, defender, _) = rotating_reserves_battle_fixture();
    install_extra_medics(&mut active);
    let before_strength = active.divisions.iter().find(|d| d.id == held).unwrap().strength;
    activate_army_ability(&mut active, CountryId(0), scope, "extra_medics").unwrap();
    active.event_queue.script_military_hour = None;
    let baseline = full_roundtrip(&{
        let mut w = active.clone();
        w.army_command.army_ability_activations.clear();
        w
    });
    let continued = full_roundtrip(&active);
    let mut plain = baseline;
    let mut one = continued.clone();
    let mut eight = continued.clone();
    hourly_batch(&mut plain, 0, 24, 1);
    hourly_batch(&mut one, 0, 24, 1);
    hourly_batch(&mut eight, 0, 24, 8);
    assert!(
        one.divisions.iter().find(|d| d.id == held).unwrap().strength < before_strength,
        "the actual land-combat casualty path must exercise casualty settlement"
    );
    assert!(
        one.divisions.iter().find(|d| d.id == defender).unwrap().strength < FULL,
        "the opposing live division participates in the same hourly battle"
    );
    assert_eq!(
        one.divisions.iter().find(|d| d.id == held).unwrap().strength,
        plain.divisions.iter().find(|d| d.id == held).unwrap().strength,
        "trickleback changes returned people, not combat strength loss"
    );
    assert!(
        returned_manpower_units(&one, 0) > returned_manpower_units(&plain, 0),
        "the paid modifier reaches the real manpower/trickle ledger after casualties"
    );
    assert_eq!(
        aoww_core::testkit::world_bytes(&one),
        aoww_core::testkit::world_bytes(&eight),
        "hourly settlement remains thread deterministic"
    );
    let mut resumed = continued;
    hourly_batch(&mut resumed, 0, 24, 1);
    assert_eq!(
        aoww_core::testkit::world_bytes(&one),
        aoww_core::testkit::world_bytes(&resumed),
        "a full save retains the paid casualty modifier through real settlement"
    );
}

#[test]
fn extra_medics_reaches_the_actual_hourly_sailing_casualty_path() {
    let (mut active, scope, held, _) = extra_medics_at_sea_fixture();
    activate_army_ability(&mut active, CountryId(0), scope, "extra_medics").unwrap();
    active.event_queue.script_military_hour = None;
    let mut plain = active.clone();
    plain.army_command.army_ability_activations.clear();
    let before = active.divisions.iter().find(|d| d.id == held).unwrap().strength;
    hourly_batch(&mut plain, 0, 24, 1);
    hourly_batch(&mut active, 0, 24, 1);
    assert!(
        active.logistics.transit.sailings.iter().any(|s| s.division == held),
        "four defenders keep the arrival under fire so repeated hours settle sea casualties"
    );
    assert!(
        active.divisions.iter().find(|d| d.id == held).unwrap().strength < before,
        "the voyage admits this division to a real enemy front before the hourly sea-loss settlement"
    );
    assert!(
        returned_manpower_units(&active, 0) > returned_manpower_units(&plain, 0),
        "the at-sea settle_casualties caller receives the same paid modifier snapshot"
    );
}

#[test]
fn province_equipment_attrition_does_not_create_medical_manpower_returns() {
    let (mut w, scope, hq_template, division) = aoww_core::testkit::hq::fixture();
    install_extra_medics(&mut w);
    let hoisted = w.capital[0].raw();
    deploy_army_hq(&mut w, CountryId(0), scope, hq_template, hoisted).unwrap();
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    activate_army_ability(&mut w, CountryId(0), scope, "extra_medics").unwrap();
    let manpower = w.pools.manpower[0];
    let carry = w.countries.trickle_carry[0];
    apply_province_attrition(&mut w, vec![(division, 24.0)]);
    assert_eq!(
        (w.pools.manpower[0], w.countries.trickle_carry[0]),
        (manpower, carry),
        "province equipment attrition has no casualties to send through field-hospital/ability manpower return"
    );
}

#[test]
fn rotating_reserves_requires_ready_real_hq_and_only_then_charges_command_power() {
    let (mut w, scope, hq_template, _) = aoww_core::testkit::hq::fixture();
    install_rotating_reserves(&mut w);
    let mut marshal = w.clone();
    let group = ArmyAbilityScope::Group(marshal.army_command.army_groups[0].id);
    assert!(activate_army_ability(&mut marshal, CountryId(0), group, "rotating_reserves").is_err());
    let before = aoww_core::testkit::world_bytes(&w);
    let cp = w.experience.command_power[0];
    assert!(activate_army_ability(&mut w, CountryId(0), scope, "rotating_reserves").unwrap_err().to_string().contains("ready HQ"));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "no-HQ rejection is atomic");
    assert_eq!(w.experience.command_power[0], cp);
    let province = w.capital[0];
    deploy_army_hq(&mut w, CountryId(0), scope, hq_template, province.raw()).unwrap();
    assert!(!army_ability_has_ready_hq(&w, CountryId(0), scope, 71));
    assert!(activate_army_ability(&mut w, CountryId(0), scope, "rotating_reserves").unwrap_err().to_string().contains("ready HQ"));
    assert_eq!(w.experience.command_power[0], cp, "deployment delay cannot spend ability CP");
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    assert!(army_ability_has_ready_hq(&w, CountryId(0), scope, 72));
    let cost = aoww_core::sim::army_abilities::army_ability_cost(&w, CountryId(0), scope, "rotating_reserves").unwrap();
    activate_army_ability(&mut w, CountryId(0), scope, "rotating_reserves").unwrap();
    assert_eq!(w.experience.command_power[0], cp - cost);
    let duplicate = aoww_core::testkit::world_bytes(&w);
    assert!(activate_army_ability(&mut w, CountryId(0), scope, "rotating_reserves").is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), duplicate, "duplicate activation cannot charge twice");
}

#[test]
fn rotating_reserves_snapshot_is_scoped_timed_and_survives_a_full_save_reload() {
    let (mut w, scope, hq_template, division) = aoww_core::testkit::hq::fixture();
    install_rotating_reserves(&mut w);
    let hoisted = w.capital[0].raw();
    deploy_army_hq(&mut w, CountryId(0), scope, hq_template, hoisted).unwrap();
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    activate_army_ability(&mut w, CountryId(0), scope, "rotating_reserves").unwrap();
    let find = |w: &World, hour| ability_combat_snapshot(w, hour).into_iter().find(|r| r.0 == division).map(|r| r.1.land_reinforce_rate);
    assert_eq!(find(&w, 71), None);
    assert_eq!(find(&w, 72), Some(0.06));
    assert_eq!(find(&w, 239), Some(0.06));
    assert_eq!(find(&w, 240), None);
    assert_eq!(
        ability_combat_snapshot(&w, 72).iter().find(|r| r.0 == division).unwrap().1.land_reinforce_rate,
        0.06,
        "the modifier is emitted for the actual paid army member"
    );
    w.event_queue.script_military_hour = None;
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut resumed = w.clone();
    resumed.army_command.army_ability_activations.clear();
    aoww_core::testkit::decode_world(&mut resumed, bytes).unwrap();
    assert_eq!(resumed.army_command.army_ability_activations, w.army_command.army_ability_activations);
    assert!(army_abilities_valid(&resumed));
    assert_eq!(find(&resumed, 72), Some(0.06));
    assert_eq!(find(&resumed, 239), Some(0.06));
    assert_eq!(find(&resumed, 240), None);
}

#[test]
fn new_battle_reserve_rolls_match_split_hours_and_threads() {
    let (mut seed, _, held, reserve, defender, province) = rotating_reserves_battle_fixture();
    seed.army_command.front_line.clear();
    seed.army_command.land_reserve_front.clear();
    seed.army_command.land_reserve_battles.clear();
    // One attacker recovers enough organisation to become eligible in hour two.
    // A fresh battle would admit it automatically; a continuing one must roll.
    let late = seed.divisions.iter_mut().find(|d| d.id == reserve).unwrap();
    late.org = FULL / 10 - 1;
    seed.countries.template_combat[0][late.template_id as usize].as_mut().unwrap().morale = 0.3;
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut seed.st).defines);
    defs.org_regain_supplied = 20;
    defs.org_regain_unsupplied = 20;
    defs.reinforce_chance = 0.0;

    let mut split = seed.clone();
    hourly_batch(&mut split, 0, 1, 1);
    assert!(split.army_command.land_reserve_battles.contains(&(province as u32)));
    assert!(!split.army_command.front_line.contains(&reserve));
    assert!(split.divisions.iter().find(|d| d.id == reserve).unwrap().org >= FULL / 10);
    let mut guaranteed = split.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut guaranteed.st).defines).reinforce_chance = 1.0;
    hourly_batch(&mut guaranteed, 1, 1, 1);
    assert!(guaranteed.army_command.front_line.contains(&reserve), "the recovered unit fits on the line");
    hourly_batch(&mut split, 1, 1, 1);
    assert!(!split.army_command.front_line.contains(&reserve));
    assert!(split.army_command.front_line.contains(&held));
    assert!(split.army_command.front_line.contains(&defender));
    for threads in [1, 8] {
        let mut batched = seed.clone();
        hourly_batch(&mut batched, 0, 2, threads);
        assert_eq!(batched.army_command.front_line, split.army_command.front_line);
        assert_eq!(batched.army_command.land_reserve_front, split.army_command.land_reserve_front);
        assert_eq!(batched.army_command.land_reserve_battles, split.army_command.land_reserve_battles);
    }
}

#[test]
fn rotating_reserves_changes_actual_hourly_battle_admission_and_survives_save_and_threads() {
    let (mut active, scope, held, reserve, defender, province) = rotating_reserves_battle_fixture();
    activate_army_ability(&mut active, CountryId(0), scope, "rotating_reserves").unwrap();
    active.event_queue.script_military_hour = None;
    let (active_day, hour) = rotating_reserves_roll_slot(3..10, reserve, province);
    active.day = active_day;
    let absolute = active.day as u64 * 24 + hour as u64;
    assert!(army_ability_has_ready_hq(&active, CountryId(0), scope, absolute));
    let battle_width = active.st.prov_width.get(province).copied().unwrap_or((70, 35)).0 as f32;
    assert!(
        active.countries.template_combat[0][active.divisions.iter().find(|d| d.id == held).unwrap().template_id as usize]
            .unwrap()
            .profile
            .width
            < battle_width,
        "the held line leaves frontage for reserve admission"
    );
    let native = land_reinforcement_modifiers(&active, absolute).into_iter().find(|r| r.0 == reserve).unwrap().1;
    assert_eq!(native, Some(0.0), "the checked national/assigned/HQ snapshot reaches this real reserve");
    let ability = ability_combat_snapshot(&active, absolute).into_iter().find(|r| r.0 == reserve).unwrap().1.land_reinforce_rate;
    assert!((ability - 0.06).abs() < 1e-6, "the paid ability snapshot reaches the same reserve");
    let roll = rotating_reserves_roll(active.day, hour, reserve, province) as f32;
    assert!(0.02 < roll && roll < 0.08, "the deterministic battle roll distinguishes base from base plus ability");
    assert!(
        (combat::reinforce_chance_with_modifiers(
            &active.st.defines,
            DivisionKind::Infantry.base_speed_m_h() as f32,
            0.0,
            native.unwrap() + ability
        ) - 0.08)
            .abs()
            < 1e-6
    );

    let mut baseline = active.clone();
    baseline.army_command.army_ability_activations.clear();
    rotating_reserves_batch(&mut baseline, hour, 1);
    assert!(!baseline.army_command.land_reserve_front.iter().any(|r| r.0 == reserve), "base chance rejects this reserve");
    assert!(baseline.army_command.land_reserve_front.iter().any(|r| r.0 == held));
    assert!(baseline.army_command.land_reserve_front.iter().any(|r| r.0 == defender));

    let mut one = active.clone();
    rotating_reserves_batch(&mut one, hour, 1);
    assert!(
        one.army_command.land_reserve_front.contains(&(reserve, province as u32)),
        "the active ability admits the reserve in the real battle"
    );
    let mut eight = active.clone();
    rotating_reserves_batch(&mut eight, hour, 8);
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight), "parallel hourly combat is deterministic");

    let bytes = aoww_core::testkit::encode_world_with_header(&active).unwrap();
    let mut resumed = active.clone();
    resumed.army_command.army_ability_activations.clear();
    aoww_core::testkit::decode_world(&mut resumed, bytes).unwrap();
    assert!(army_abilities_valid(&resumed));
    rotating_reserves_batch(&mut resumed, hour, 1);
    assert_eq!(
        aoww_core::testkit::world_bytes(&one),
        aoww_core::testkit::world_bytes(&resumed),
        "full-save continuation preserves the actual admission decision"
    );

    let mut expired = active;
    let (expired_day, expired_hour) = rotating_reserves_roll_slot(10..17, reserve, province);
    expired.day = expired_day;
    let expired_absolute = expired.day as u64 * 24 + expired_hour as u64;
    assert!(ability_combat_snapshot(&expired, expired_absolute).iter().all(|r| r.0 != reserve || r.1.land_reinforce_rate == 0.0));
    let expired_roll = rotating_reserves_roll(expired.day, expired_hour, reserve, province);
    assert!(0.02 < expired_roll && expired_roll < 0.08);
    rotating_reserves_batch(&mut expired, expired_hour, 1);
    assert!(
        !expired.army_command.land_reserve_front.iter().any(|r| r.0 == reserve),
        "an expired activation does not admit at the same base-only window"
    );
}

#[test]
fn actual_battalions_and_cost_modifier_charge_once_in_hundredth_cp() {
    let (mut w, army, _, _) = fixture();
    assert_eq!(aoww_core::sim::army_abilities::army_ability_cost(&w, CountryId(0), army, "glider_planes"), Some(30));
    w.countries.country_mods[0].command_abilities_cost_factor = 0.5;
    let cp = w.experience.command_power[0];
    activate_army_ability(&mut w, CountryId(0), army, "glider_planes").unwrap();
    assert_eq!(w.experience.command_power[0], cp - 45);
    assert_eq!(w.army_command.army_ability_activations[0].paid_battalions, 3);
    aoww_core::assert_world_unchanged!(w, {
        assert!(activate_army_ability(&mut w, CountryId(0), army, "glider_planes").is_err());
    });
}

#[test]
fn unaffordable_missing_ability_trait_foreign_empty_or_wounded_reject_atomically() {
    let (w, army, _, _) = fixture();
    for case in 0..7 {
        let mut w = w.clone();
        let mut owner = 0;
        let mut ability = "glider_planes";
        match case {
            0 => w.experience.command_power[0] = 29,
            1 => ability = "unknown",
            2 => {
                w.people.traits_removed.entry("actual_general".into()).or_default().push("actual_unlock".into());
            }
            3 => owner = 1,
            4 => w.army_command.armies[0].general = None,
            5 => w.divisions[0].strength = 0,
            _ => {
                w.people.traits_added.entry("actual_general".into()).or_default().push("wounded".into());
            }
        }
        let before = aoww_core::testkit::world_bytes(&w);
        assert!(activate_army_ability(&mut w, CountryId(owner), army, ability).is_err(), "case {case}");
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "case {case}");
    }
}

#[test]
fn unlocked_gliders_do_nothing_until_paid_and_then_change_real_lift_and_org() {
    let (mut w, army, _, division) = fixture();
    let tid = w.divisions[0].template_id as usize;
    assert!(unit_leader_has_ability(&w, w.army_command.armies[0].general.unwrap(), "glider_planes"));
    assert_eq!(aoww_core::sim::paradrop::paradrop_planes_needed_for(&w, &w.divisions[0], &w.training_state.templates[0][tid]), 135);
    assert_eq!(paradrop_modifiers(&w, &w.divisions[0]).paradrop_organization_factor, 0.0);
    activate_army_ability(&mut w, CountryId(0), army, "glider_planes").unwrap();
    assert_eq!(aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap().planes_needed, 122);
    let s = drop(&mut w, division, 4);
    assert_eq!(s.departed, 122);
    assert_eq!(s.survived, 122);
    assert_eq!(w.divisions[0].org, FULL);
}

#[test]
fn field_marshal_group_ability_uses_actual_members_and_dilutes_late_joiners() {
    let (mut w, army, group, _) = fixture();
    activate_army_ability(&mut w, CountryId(0), group, "glider_planes").unwrap();
    let __tmpl = w.divisions[0].template_id;
    let mut late = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 5, DivisionKind::Infantry, __tmpl);
    late.strength = FULL;
    late.army = army.id() as u16;
    let id = late.id;
    w.divisions.push(late);
    w.army_command.armies[0].divisions.push(id);
    let record = &w.army_command.army_ability_activations[0];
    assert_eq!(aoww_core::sim::army_abilities::army_ability_strength(&w, record, 0), 0.5);
    assert_eq!(paradrop_modifiers(&w, &w.divisions[0]).paratrooper_weight_factor, -0.05);
    w.divisions[1].army = NONE;
    w.army_command.armies[0].divisions.retain(|d| *d != id);
    assert_eq!(aoww_core::sim::army_abilities::army_ability_strength(&w, &w.army_command.army_ability_activations[0], 0), 1.0);
    activate_army_ability(&mut w, CountryId(0), army, "faster_naval_invasion_planning").unwrap();
    assert_eq!(aoww_core::sim::naval_invasion::naval_landing_modifiers(&w, &w.divisions[0]).naval_invasion_prep_speed, 0.5);
}

#[test]
fn overlapping_general_and_marshal_activation_cannot_stack_or_pay_twice() {
    let (mut w, army, group, _) = fixture();
    activate_army_ability(&mut w, CountryId(0), army, "glider_planes").unwrap();
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert!(activate_army_ability(&mut w, CountryId(0), group, "glider_planes").unwrap_err().to_string().contains("overlapping"))
    );
}

#[test]
fn duration_and_cooldown_use_actual_hours_and_end_on_the_exact_boundary() {
    let (mut w, army, _, _) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).abilities.get_mut("glider_planes").unwrap().cooldown = 12;
    w.event_queue.script_military_hour = Some(8);
    activate_army_ability(&mut w, CountryId(0), army, "glider_planes").unwrap();
    let r = &w.army_command.army_ability_activations[0];
    assert_eq!((r.started_hour, r.expires_hour, r.cooldown_until_hour), (8, 176, 188));
    assert_eq!(next_army_ability_change(&w, 8), Some(176));
    assert_eq!(aoww_core::sim::army_abilities::army_ability_strength(&w, r, 175), 1.0);
    assert_eq!(aoww_core::sim::army_abilities::army_ability_strength(&w, r, 176), 0.0);
    w.event_queue.script_military_hour = Some(176);
    assert!(
        aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), army, "glider_planes")
            .unwrap_err()
            .to_string()
            .contains("cooldown")
    );
    w.event_queue.script_military_hour = Some(188);
    reconcile_army_abilities(&mut w);
    assert!(w.army_command.army_ability_activations.is_empty());
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), army, "glider_planes").is_ok());
}

#[test]
fn capture_country_transfer_role_loss_and_replacement_invalidate_without_refund() {
    let (mut original, army, _, _) = fixture();
    activate_army_ability(&mut original, CountryId(0), army, "glider_planes").unwrap();
    let cp = original.experience.command_power[0];
    for case in 0..5 {
        let mut w = original.clone();
        match case {
            0 => {
                let ch = w.army_command.armies[0].general.unwrap();
                let province = w.capital[1];
                capture_army_leader(&mut w, ch, 1, Some(province.raw())).unwrap();
            }
            1 => {
                w.people.characters[0].remove("actual_general");
                w.people.characters[1].insert("actual_general".into());
            }
            2 => Arc::make_mut(&mut w.people.character_data).characters[w.army_command.armies[0].general.unwrap() as usize].leader = None,
            3 => w.army_command.armies[0].general = w.army_command.army_groups[0].marshal,
            _ => w.army_command.armies.clear(),
        }
        reconcile_army_abilities(&mut w);
        assert!(w.army_command.army_ability_activations.is_empty(), "case {case}");
        assert_eq!(w.experience.command_power[0], cp);
    }
}

#[test]
fn real_country_and_assigned_preparation_sources_accumulate_without_repricing() {
    let (mut w, _, _, division) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits)
        .traits
        .get_mut("actual_unlock")
        .unwrap()
        .modifiers
        .insert("air_invasion_preparation".into(), -0.25);
    w.countries.country_mods[0].air_invasion_preparation = -0.25;
    assert_eq!(aoww_core::sim::paradrop::air_invasion_prepare_days_for(&w, CountryId(0), &[division]), 4);
    aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(0), 4, &[division]).unwrap();
    advance_air_invasion_preparation(&mut w, 24);
    assert_eq!(w.air.invasions[0].clock.work, 48_000_000);
    w.day = 1;
    let before = w.air.invasions.clone();
    advance_air_invasion_preparation(&mut w, 24);
    assert_eq!(w.air.invasions, before);
    w.countries.country_mods[0].air_invasion_preparation = 0.0;
    w.army_command.armies[0].general = None;
    advance_air_invasion_preparation(&mut w, 48);
    assert_eq!(w.air.invasions[0].clock.work, 72_000_000);
    assert_eq!(w.air.invasions[0].days_left, 4, "completed faster hours are retained");
}

#[test]
fn fresh_activation_flushes_old_work_and_expiry_integrates_the_last_active_interval() {
    let (mut w, army, _, division) = fixture();
    let def = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).abilities.get_mut("glider_planes").unwrap();
    def.duration = 24;
    def.modifiers.insert("air_invasion_preparation".into(), -0.5);
    aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(0), 4, &[division]).unwrap();
    w.event_queue.script_military_hour = Some(24);
    activate_army_ability(&mut w, CountryId(0), army, "glider_planes").unwrap();
    assert_eq!(w.air.invasions[0].clock.work, 24_000_000);
    advance_air_invasion_preparation(&mut w, 48);
    assert_eq!(w.air.invasions[0].clock.work, 72_000_000);
    w.event_queue.script_military_hour = Some(48);
    reconcile_army_abilities(&mut w);
    advance_air_invasion_preparation(&mut w, 72);
    assert_eq!(w.air.invasions[0].clock.work, 96_000_000);
}

#[test]
fn independent_aa_without_fighters_kills_only_the_real_lift_once_and_damages_cargo() {
    let (mut w, _, _, division) = fixture();
    let target = hostile_target(&mut w);
    let fuel = w.pools.fuel[0];
    let cp = w.experience.command_power[0];
    let s = drop(&mut w, division, target);
    assert_eq!(s.departed, 135);
    assert!(s.lost() > 0);
    assert_eq!(s.disruption, 0);
    assert!(
        s.flight.wings[0]
            .aa_encounters
            .iter()
            .any(|e| e.state as usize == aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap())
    );
    assert_eq!((w.pools.transports[0], w.air.wings[0].count), (300 - s.lost() as i32, 200 - s.lost()));
    assert!(w.divisions[0].strength < FULL);
    assert!(w.pools.fuel[0] < fuel);
    assert_eq!(w.experience.command_power[0], cp);
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn already_encountered_air_zone_still_applies_a_new_hostile_states_aa() {
    let (mut w, _, _, division) = fixture();
    let target = hostile_target(&mut w);
    let s = drop(&mut w, division, target);
    let actor = &s.flight.wings[0];
    assert!(actor.outbound.provinces.len() > 2, "real pixel route contains multiple same-zone legs");
    assert_eq!(actor.encounters.len(), 1, "fighter contact is deduplicated across those legs");
    let source = aoww_core::sim::world_map_state::state_of_province(&w, s.flight.source).unwrap();
    let hostile = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    assert_ne!(source, hostile);
    assert!(actor.aa_encounters.iter().any(|e| e.state as usize == source));
    assert!(actor.aa_encounters.iter().any(|e| e.state as usize == hostile));
    assert!(s.lost() > 0, "new hostile AA must fire even after the zone's fighter contact is consumed");
    assert_eq!((w.pools.transports[0], w.air.wings[0].count), (300 - s.lost() as i32, 200 - s.lost()));
}

#[test]
fn active_glider_defense_reduces_independent_aa_and_never_fighter_disruption() {
    let (mut base, army, _, division) = fixture();
    let target = hostile_target(&mut base);
    // Isolate AA defense from gliders' separate weight reduction.
    Arc::make_mut(&mut Arc::make_mut(&mut base.st).border_war_traits)
        .abilities
        .get_mut("glider_planes")
        .unwrap()
        .modifiers
        .remove("paratrooper_weight_factor");
    let mut protected = base.clone();
    activate_army_ability(&mut protected, CountryId(0), army, "glider_planes").unwrap();
    let bare = drop(&mut base, division, target);
    let defended = drop(&mut protected, division, target);
    assert_eq!(bare.departed, defended.departed);
    assert!(defended.lost() < bare.lost());
    assert!(defended.lost() > 0);
    assert_eq!((bare.disruption, defended.disruption), (0, 0));
    assert_eq!(base.pools.transports[0], 300 - bare.lost() as i32);
    assert_eq!(protected.pools.transports[0], 300 - defended.lost() as i32);
}

#[test]
fn fighter_losses_precede_aa_and_both_share_one_physical_plane_budget() {
    let (mut w, _, _, division) = fixture();
    let target = hostile_target(&mut w);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let state_id = w.st.states[state].id;
    let map = Arc::get_mut(&mut Arc::make_mut(&mut w.st).map).unwrap();
    map.air_bases.insert(state_id, aoww_core::map::AirBaseLocation { province: target, position: map.centroid[target as usize] });
    w.buildings.state_air_base[state] = 10;
    w.countries.country_mods[1].air_range_factor = 1_000.0;
    let mut fighter = new_wing(&mut w, CountryId(1), state as u16, AirWingType::Fighter, 100);
    w.pools.fighters[1] = 100;
    fighter.target_zone = Some(0);
    fighter.mission = AirMission::Interception;
    fighter.days_in_zone = 30;
    fighter.mission_efficiency = 100;
    w.air.wings.push(fighter);
    w.logistics.airport_fuel_buffers.push(aoww_logistics::fuel::AirportFuelBuffer {
        owner: 1,
        province: target,
        capacity_micro: 1_000_000_000_000,
        stored_micro: 1_000_000_000_000,
        transferred_micro: 1_000_000_000_000,
        ..Default::default()
    });
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    aoww_core::testkit::full_air_detection(defs);
    defs.air_interception_distance_scale = 0.0;
    defs.air_interception_damage_scale = 1.0;
    defs.air_damage_stats_mult = 1.0;
    defs.air_damage_scale = 0.1;
    defs.air_hours_delay_after_combat = 12.0;
    defs.air_plane_hp_per_defence = 1.0;
    defs.air_attack_night_factor = 1.0;
    let mut lift = transport_flight_batches(&w, &w.air.wings[0], 135, &[target as usize]).unwrap();
    assert_eq!(lift.len(), 1, "one anonymous physical batch isolates the ordering counterfactual");
    let mut no_aa = w.clone();
    no_aa.buildings.state_anti_air.fill(0);
    let fighter_only = drop(&mut no_aa, division, target);
    let fighter_lost = fighter_only.lost();
    assert!(fighter_lost > 0 && fighter_lost < 135, "fixture retains a real post-fighter AA target");
    let s = drop(&mut w, division, target);
    assert_eq!(s.departed, 135);
    lift[0].fighter_lost = fighter_lost;
    let mut expected = aoww_sim_naval_air::transport_planes::TransportFlight {
        outcome: TransportSortie {
            wing: w.air.wings[0].id,
            owner: 0,
            day: w.day,
            sorties: 135,
            survived: 135 - fighter_lost,
            ..Default::default()
        },
        batches: lift,
    };
    paradrop_static_aa(&w, &w.air.wings[0], target, 0.0, &mut expected);
    let aa_lost = expected.outcome.aa_lost;
    assert_eq!(s.lost(), fighter_lost + aa_lost, "actual route AA consumes only the post-fighter physical remainder");
    assert_eq!(s.disruption, fighter_only.disruption);
    assert!(aa_lost > 0 && aa_lost <= 135 - fighter_lost);
    assert_eq!((w.pools.transports[0], w.air.wings[0].count), (300 - (135 - s.survived) as i32, 200 - (135 - s.survived)));
}

#[test]
fn full_load_clears_stale_captivity_borderwar_before_late_ability_validation() {
    let (mut w, army, _, _) = fixture();
    activate_army_ability(&mut w, CountryId(0), army, "glider_planes").unwrap();
    let commander = w.army_command.armies[0].general.unwrap();
    let bytes = aoww_core::testkit::world_bytes(&w);
    let ability_bytes = encode(&mut w).unwrap();
    // world_bytes is a headerless atomicity payload; a load must first restore its version.
    let file_bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut staged = w.clone();
    let province = staged.capital[1];
    capture_army_leader(&mut staged, commander, 1, Some(province.raw())).unwrap();
    staged.war.conflicts.border_wars.push(aoww_world::state::border_war::BorderWar {
        attacker: aoww_world::state::border_war::BorderWarSide { state: 0, country: 0, leader: Some(commander), ..Default::default() },
        defender: aoww_world::state::border_war::BorderWarSide { state: 1, country: 1, ..Default::default() },
        ..Default::default()
    });
    aoww_core::testkit::decode_world(&mut staged, file_bytes).unwrap();
    assert!(staged.people.captured_army_leaders.is_empty() && staged.war.conflicts.border_wars.is_empty());
    assert!(army_abilities_valid(&staged));
    assert_eq!(aoww_core::testkit::world_bytes(&staged), bytes);
    capture_army_leader(&mut staged, commander, 1, Some(province.raw())).unwrap();
    let mut reader = Bin::reader(ability_bytes);
    reader.header(&mut Header::default());
    state_army_abilities(&mut staged, &mut reader);
    reader.done().unwrap();
    assert!(!army_abilities_valid(&staged), "early structural acceptance must not replace complete-state source validation");
}

#[test]
fn friendly_or_foreign_uncontrolled_target_aa_does_not_fire_at_own_lift() {
    let (mut own, _, _, division) = fixture();
    own.buildings.state_anti_air[0] = 5;
    assert_eq!(drop(&mut own, division, 4).lost(), 0);
    let (mut mixed, _, _, division) = fixture();
    let target = hostile_target(&mut mixed);
    let state = aoww_core::sim::world_map_state::state_of_province(&mixed, target).unwrap();
    mixed.controller[mixed.st.states[state].capital as usize] = aoww_types::CountryId(0);
    let s = if target == mixed.st.states[state].capital {
        let other = mixed.st.states[state].provinces.iter().copied().find(|&p| mixed.controller[p as usize] == 1).unwrap();
        drop(&mut mixed, division, other)
    } else {
        drop(&mut mixed, division, target)
    };
    assert_eq!(s.lost(), 0, "enemy province cannot borrow a friendly-held state AA battery");
}

fn install_test_ability(w: &mut World, id: &str, modifiers: &[(&str, f64)], supply_hours: u64) {
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
    catalog.abilities.insert(
        id.into(),
        army_ability_data::ArmyAbilityDef {
            name: id.to_uppercase(),
            cost: 0.0,
            duration: 168,
            supply_hours,
            modifiers: modifiers.iter().map(|&(k, v)| (k.to_string(), v)).collect(),
            ..Default::default()
        },
    );
}

#[test]
fn ability_modifiers_reach_march_upkeep_supply_and_war_support() {
    let (mut w, army, _, id) = fixture();
    install_test_ability(
        &mut w,
        "staff_office_plan",
        &[
            ("dig_in_speed", 6.0),
            ("planning_decay_rate_factor", -0.2),
            ("dont_lose_dig_in_on_attack", 1.0),
            ("org_loss_when_moving", -0.1),
            ("heat_attrition_factor", -0.35),
            ("attrition", -0.12),
            ("no_supply_grace", 168.0),
            ("war_support_reduction_on_damage", 0.2),
        ],
        240,
    );
    w.event_queue.script_military_hour = Some(24);
    activate_army_ability(&mut w, CountryId(0), army, "staff_office_plan").unwrap();
    let values = ability_values_by_division(&w, &["dig_in_speed", "planning_decay_rate_factor"], 30);
    assert_eq!(values[&id], vec![6.0, -0.2]);
    let march = ability_march_snapshot(&w, 30);
    let row = march.iter().find(|r| r.0 == id).unwrap().1;
    assert!(row.keep_dig_in);
    assert!(
        (row.org_loss_when_moving + 0.1).abs() < 1e-6 && (row.heat_attrition + 0.35).abs() < 1e-6 && (row.attrition + 0.12).abs() < 1e-6
    );
    assert_eq!(row.supplied_until_hour, 24 + 240, "the longer of grace and supply_units counts from activation");
    assert!(ability_march_snapshot(&w, 24 + 168).is_empty(), "effects end with the ability");
    // Men lost under the ability cost war support: 0.1% per 1,000 men x 0.2.
    let index = w.divisions.iter().position(|d| d.id == id).unwrap();
    let d = w.divisions[index];
    let manpower = w.training_state.templates[0].get(d.template_id as usize).map_or(10_000, |t| t.manpower_cost_from(&w.st.unit_data));
    let mut lost = vec![0; w.divisions.len()];
    lost[index] = 1000;
    let before = w.politics.war_support[0];
    settle_ability_war_support(&mut w, &lost, 30);
    assert_eq!(before - w.politics.war_support[0], (manpower as f64 * 0.2 / 1000.0).round() as i32);
    let (mut plain, _, _, _) = fixture();
    let before = plain.politics.war_support[0];
    settle_ability_war_support(&mut plain, &lost, 30);
    assert_eq!(plain.politics.war_support[0], before, "no ability, no war support cost");
}

#[test]
fn toggle_ability_pays_daily_closes_when_unpaid_and_survives_save() {
    let (mut w, army, _, id) = fixture();
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
    catalog.abilities.insert(
        "staff_office_plan".into(),
        army_ability_data::ArmyAbilityDef {
            name: "ABILITY_PROBING_ATTACK".into(),
            cost: 0.1,
            duration: -1,
            cancelable: true,
            modifiers: [("dont_lose_dig_in_on_attack".into(), 1.0), ("offence".into(), -0.2)].into(),
            ..Default::default()
        },
    );
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    let cost = aoww_core::sim::army_abilities::army_ability_cost(&w, CountryId(0), army, "staff_office_plan").unwrap();
    assert!(cost > 0);
    w.experience.command_power[0] = cost * 2;
    activate_army_ability(&mut w, CountryId(0), army, "staff_office_plan").unwrap();
    let r = w.army_command.army_ability_activations[0].clone();
    assert_eq!((r.expires_hour, r.cooldown_until_hour, r.next_charge_hour), (u64::MAX, u64::MAX, 48));
    assert_eq!(w.experience.command_power[0], cost, "opening pays once");
    assert!(ability_march_snapshot(&w, 40).iter().any(|r| r.0 == id && r.1.keep_dig_in));
    let resumed = full_roundtrip(&w);
    assert_eq!(resumed.army_command.army_ability_activations, w.army_command.army_ability_activations);
    assert_eq!(next_army_ability_change(&w, 40), Some(48), "the daily charge splits the hourly batch");
    w.event_queue.script_military_hour = Some(48);
    charge_toggle_army_abilities(&mut w, 48);
    assert_eq!(w.experience.command_power[0], 0, "the first full day pays again");
    assert_eq!(w.army_command.army_ability_activations[0].next_charge_hour, 72);
    w.event_queue.script_military_hour = Some(72);
    charge_toggle_army_abilities(&mut w, 72);
    reconcile_army_abilities(&mut w);
    assert!(w.army_command.army_ability_activations.is_empty(), "an unpaid day closes it (no cooldown)");
    assert!(ability_march_snapshot(&w, 72).is_empty());
    // Closing by hand never refunds.
    w.experience.command_power[0] = cost * 3;
    activate_army_ability(&mut w, CountryId(0), army, "staff_office_plan").unwrap();
    assert!(aoww_core::sim::army_abilities::army_ability_cancel_check(&w, CountryId(0), army, "missing").is_err());
    cancel_army_ability(&mut w, CountryId(0), army, "staff_office_plan").unwrap();
    assert!(w.army_command.army_ability_activations.is_empty());
    assert_eq!(w.experience.command_power[0], cost * 2);
}

#[test]
fn attacked_forts_lose_at_most_one_level_a_day() {
    let (mut w, _, _, _) = fixture();
    let p = (0..w.controller.len()).find(|&p| w.st.land[p]).unwrap();
    w.buildings.land_forts[p] = 3;
    w.buildings.land_fort_damage[p] = 0;
    let mut siege = std::collections::BTreeMap::new();
    siege.insert(p as u32, (10_000u32, 3.0f32));
    settle_combat_fort_damage(&mut w, &siege);
    assert_eq!((w.buildings.land_forts[p], w.buildings.land_fort_damage[p]), (2, 1), "a long siege still takes one level a day");
    siege.insert(p as u32, (0, 0.0));
    w.day += 1;
    settle_combat_fort_damage(&mut w, &siege);
    assert_eq!(w.buildings.land_forts[p], 2, "no attacked hour, no damage");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).land_combat_fort_damage_chance = 0.0;
    siege.insert(p as u32, (10_000, 3.0));
    settle_combat_fort_damage(&mut w, &siege);
    assert_eq!(w.buildings.land_forts[p], 2);
}

#[test]
fn an_actual_hourly_attack_on_a_fort_records_the_siege() {
    let (mut w, _, _, _, _, target) = rotating_reserves_battle_fixture();
    w.buildings.land_forts[target] = 3;

    let ledger = aoww_core::testkit::scenarios::land_batch(&mut w, 0, 3);
    let siege = ledger.fort_siege.get(&(target as u32)).copied().expect("the attacked fort is recorded");
    assert!(siege.0 > 0 && siege.1 >= 1.0, "{siege:?}");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).land_combat_fort_damage_chance = 100.0;
    settle_combat_fort_damage(&mut w, &ledger.fort_siege);
    assert_eq!(w.buildings.land_forts[target], 2);
}
