//! Border wars: starting one by script, the triggers, the fight, its endings and saves.
use aoww_core::save::Bin;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::KINDS;
use aoww_core::sim::LendLeaseLine;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::border_hour_state_valid;
use aoww_core::testkit::scenarios::border_war_participant_ids;
#[cfg(test)]
use aoww_core::testkit::scenarios::border_war_power;
use aoww_core::testkit::scenarios::character_scope_trigger;
use aoww_core::testkit::scenarios::reconcile_border_hour_units;
use aoww_core::testkit::scenarios::state_border_wars;
use aoww_core::testkit::scenarios::tick_border_wars_hour;
use aoww_core::testkit::steps::send_volunteers;
use aoww_sim_land::border_war;
use std::collections::BTreeMap;
use std::sync::Arc;

use aoww_core::testkit::border::{FRA, GER, TAGS, battlefield_province, leaders_world, script, start_scored, states};

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &TAGS, 2, 2);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0)
}

fn start(w: &mut World, extra: &str) -> (usize, usize) {
    let (a, d) = states(w);
    let (ia, id) = (w.st.states[a].id, w.st.states[d].id);
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!(
            "start_border_war = {{ {extra} attacker = {{ state = {ia} num_provinces = 2 on_win = a.1 on_lose = a.2 }} defender = {{ state = {id} on_win = d.1 on_lose = d.2 }} }}"
        )),
        GER,
    );
    (a, d)
}

/// Moves `n` of `c`'s divisions into state `s` (at full strength and organisation).
fn garrison(w: &mut World, c: u16, s: usize, n: usize) {
    let p = battlefield_province(w, s);
    for d in w.divisions.iter_mut().filter(|d| d.owner == c).take(n) {
        d.loc = p;
        d.strength = FULL;
        d.org = FULL;
    }
}

#[test]
fn hourly_border_planning_preserves_native_daily_rates_and_partial_save() {
    for combat in [false, true] {
        let mut w = world();
        let (a, d) = start(&mut w, "minimum_duration_in_days = 100");
        garrison(&mut w, GER, a, 1);
        if combat {
            garrison(&mut w, FRA, d, 1);
        } else {
            clear(&mut w, FRA, d);
        }
        let p = battlefield_province(&w, a);
        let unit = w.divisions.iter().position(|u| u.owner == GER && u.loc == p).unwrap();
        let id = w.divisions[unit].id;
        w.divisions[unit].planning = 100;
        w.divisions[unit].next = NO_HOP;
        w.divisions[unit].progress_m = 0;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).planning_gain = 0.02;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).planning_decay = 0.01;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).border_war_attrition = 0.0;
        for hour in 1..=7 {
            tick_border_wars_hour(&mut w, hour);
        }
        assert!(!w.war.conflicts.border_wars[0].planning_carry.is_empty());
        let mut codec = Bin::writer();
        codec.header(&mut aoww_core::save::Header::default());
        state_border_wars(&mut w, &mut codec);
        let bytes = codec.written().unwrap();
        let mut resumed = w.clone();
        resumed.war.conflicts.border_wars.clear();
        let mut read = Bin::reader(bytes);
        read.header(&mut aoww_core::save::Header::default());
        state_border_wars(&mut resumed, &mut read);
        read.done().unwrap();
        for hour in 8..=24 {
            tick_border_wars_hour(&mut w, hour);
            tick_border_wars_hour(&mut resumed, hour);
        }
        let planning = w.divisions.iter().find(|u| u.id == id).unwrap().planning;
        assert_eq!(planning, if combat { 90 } else { 120 }, "daily planning rate survives hourly integer storage");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
        let checksum = aoww_core::sim::world_day::checksum(&w);
        tick_border_wars_hour(&mut w, 24);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
        let mut invalid = w.clone();
        invalid.war.conflicts.border_wars[0].planning_carry = vec![border_war::BorderPlanningCarry { division: id, micro: 24_000_000 }];
        let mut writer = Bin::writer();
        state_border_wars(&mut invalid, &mut writer);
        assert!(writer.written().is_err());
    }
}

#[test]
fn hourly_injured_unit_is_withdrawn_once_and_only_rejoins_after_native_delay() {
    for rejoin in [-1, 5] {
        let mut w = world();
        let (a, d) = start(&mut w, "minimum_duration_in_days = 100");
        clear(&mut w, GER, a);
        clear(&mut w, FRA, d);
        garrison(&mut w, GER, a, 3);
        garrison(&mut w, FRA, d, 1);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).border_war_attrition = 1.0;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).border_war_rejoin_hours = rejoin;
        w.war.conflicts.border_wars[0].balance = 1_000_000;
        let p = battlefield_province(&w, d);
        let index = w.divisions.iter().position(|u| u.owner == FRA && u.loc == p).unwrap();
        let id = w.divisions[index].id;
        w.divisions[index].org = 1;
        tick_border_wars_hour(&mut w, 1);
        assert_eq!(w.divisions[index].org, 0);
        assert_eq!(
            w.war.conflicts.border_wars[0].defender.injured,
            vec![border_war::BorderInjuredUnit { division: id, withdrawn_hour: 1 }]
        );
        w.divisions[index].org = FULL;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).border_war_attrition = 0.0;
        let mut writer = Bin::writer();
        writer.header(&mut aoww_core::save::Header::default());
        state_border_wars(&mut w, &mut writer);
        let bytes = writer.written().unwrap();
        let mut resumed = w.clone();
        resumed.war.conflicts.border_wars.clear();
        let mut reader = Bin::reader(bytes);
        reader.header(&mut aoww_core::save::Header::default());
        state_border_wars(&mut resumed, &mut reader);
        reader.done().unwrap();
        for hour in 2..=5 {
            tick_border_wars_hour(&mut w, hour);
            tick_border_wars_hour(&mut resumed, hour);
            assert!(!border_war_participant_ids(&w).contains(&id));
        }
        tick_border_wars_hour(&mut w, 6);
        tick_border_wars_hour(&mut resumed, 6);
        assert_eq!(border_war_participant_ids(&w).contains(&id), rejoin >= 0);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
        let checksum = aoww_core::sim::world_day::checksum(&w);
        tick_border_wars_hour(&mut w, 6);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    }
}

#[test]
fn injured_border_unit_survives_real_volunteer_cargo_full_restore() {
    let mut w = world();
    let (a, d) = start(&mut w, "minimum_duration_in_days = 100");
    clear(&mut w, GER, a);
    clear(&mut w, FRA, d);
    garrison(&mut w, GER, a, 3);
    garrison(&mut w, FRA, d, 1);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).border_war_attrition = 1.0;
    w.war.conflicts.border_wars[0].balance = 1_000_000;
    let province = battlefield_province(&w, d);
    let index = w.divisions.iter().position(|u| u.owner == FRA && u.loc == province).unwrap();
    let id = w.divisions[index].id;
    w.divisions[index].org = 1;
    tick_border_wars_hour(&mut w, 1);
    assert_eq!(w.war.conflicts.border_wars[0].defender.injured[0].division, id);
    w.divisions[index].org = FULL;
    let rules = Arc::make_mut(&mut Arc::make_mut(&mut w.st).volunteer_rules);
    rules.minimum_armies = 1;
    rules.army_per = 1.0;
    rules.province_per = 1.0;
    rules.transfer_days = 1;
    rules.ideology_allow = [true; 4];
    rules.ideology_tension = [0.0; 4];
    w.wars.declare(2, 3);
    send_volunteers(&mut w, CountryId(FRA), CountryId(2), &[id]).unwrap();
    assert!(!w.divisions.iter().any(|u| u.id == id));
    reconcile_border_hour_units(&mut w);
    assert!(border_hour_state_valid(&w));
    assert_eq!(w.war.conflicts.border_wars[0].defender.injured[0].division, id, "travel is not unit death");
    let bytes = encode(&w).unwrap();
    let mut restored = world();
    restored.st = w.st.clone();
    decode(&mut restored, bytes).unwrap();
    assert_eq!(
        aoww_core::sim::world_day::checksum(&restored),
        aoww_core::sim::world_day::checksum(&w),
        "late-loaded volunteer cargo validates the earlier border record"
    );
    assert!(border_hour_state_valid(&restored));
    assert_eq!(restored.army_command.volunteer_deployments[0].cargo[0].id, id);
    for hour in 2..=6 {
        tick_border_wars_hour(&mut w, hour);
        tick_border_wars_hour(&mut restored, hour);
    }
    assert_eq!(
        aoww_core::sim::world_day::checksum(&restored),
        aoww_core::sim::world_day::checksum(&w),
        "resumed hours preserve withdrawn travelling units and the random clock"
    );
    let checksum = aoww_core::sim::world_day::checksum(&restored);
    tick_border_wars_hour(&mut restored, 6);
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), checksum, "the restored hour is settled only once");
    restored.army_command.volunteer_deployments[0].cargo[0].strength = 0;
    assert!(!border_hour_state_valid(&restored), "a dead cargo unit cannot satisfy an injured-unit reference");
    reconcile_border_hour_units(&mut restored);
    assert!(restored.war.conflicts.border_wars[0].defender.injured.is_empty());
    assert!(border_hour_state_valid(&restored));
    let mut forged = w.clone();
    forged.war.conflicts.border_wars[0].defender.injured[0].division = u32::MAX;
    assert!(encode(&forged).is_err(), "complete writer validation rejects unknown unit identities");
}

fn clear(w: &mut World, c: u16, s: usize) {
    let away = (0..w.st.states.len()).find(|&i| i != s && w.state_owner[i] == c).map(|i| w.st.states[i].provinces[0]).unwrap();
    for d in w
        .divisions
        .iter_mut()
        .filter(|d| d.owner == c && w.st.state_for_province.get(d.loc as usize).copied() == Some(aoww_types::StateId(s as u32)))
    {
        d.loc = away;
    }
}

use aoww_core::testkit::encode_world as encode;

use aoww_core::testkit::decode_world as decode;
use aoww_core::testkit::steps::declare_war;

#[test]
fn a_border_war_starts_by_script_and_the_triggers_see_it() {
    let mut w = world();
    let (a, d) = start(&mut w, "minimum_duration_in_days = 14");
    assert_eq!(w.war.conflicts.border_wars.len(), 1);
    let war = &w.war.conflicts.border_wars[0];
    assert_eq!(
        (war.attacker.country, war.defender.country, war.min_days, war.combat_width),
        (GER, FRA, 14, border_war::DEFAULT_COMBAT_WIDTH)
    );
    assert!(war.change_state);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_border_war = yes"), GER), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_border_war_with = FRA"), GER), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_border_war_with = ENG"), GER), Some(false));
    let (ia, id) = (w.st.states[a].id, w.st.states[d].id);
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script(&format!("has_border_war_between = {{ attacker = {ia} defender = {id} }}")),
            GER
        ),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("{ia} = {{ has_border_war = yes }}")), GER), Some(true));
    // One state cannot be in two border wars.
    start(&mut w, "");
    assert_eq!(w.war.conflicts.border_wars.len(), 1);
    // set_border_war_data changes the modifiers and width.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("set_border_war_data = {{ attacker = {ia} defender = {id} defender_modifier = 0.15 combat_width = 100 }}")),
        GER,
    );
    assert_eq!((w.war.conflicts.border_wars[0].defender.modifier, w.war.conflicts.border_wars[0].combat_width), (150, 100));
}

#[test]
fn a_side_without_troops_loses_after_the_empty_days_and_the_winner_takes_the_state() {
    let mut w = world();
    let (a, d) = start(&mut w, "");
    garrison(&mut w, GER, a, 2);
    clear(&mut w, FRA, d);
    let days = w.st.defines.border_war_empty_days;
    for _ in 0..days - 1 {
        aoww_core::testkit::scenarios::tick_border_wars(&mut w);
        // v165 resolves each military hour once; a new summary day needs a new date.
        w.day += 1;
    }
    assert_eq!(w.war.conflicts.border_wars.len(), 1, "BORDER_WAR_WIN_DAYS_AGAINST_EMPTY_OPPONENTS not reached");
    assert_eq!(w.war.conflicts.border_wars[0].defender.empty_days, days - 1);
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    assert!(w.war.conflicts.border_wars.is_empty());
    assert_eq!(w.state_owner[d], GER, "change_state_after_war defaults to yes");
}

#[test]
fn the_stronger_side_wins_on_balance_after_the_minimum_duration() {
    let mut w = world();
    let (a, d) = start(&mut w, "change_state_after_war = no minimum_duration_in_days = 20");
    clear(&mut w, FRA, d);
    garrison(&mut w, GER, a, 3);
    garrison(&mut w, FRA, d, 1);
    let defender_province = battlefield_province(&w, d);
    let mut days = 0;
    while !w.war.conflicts.border_wars.is_empty() && days < 400 {
        let before = w.war.conflicts.border_wars[0].balance;
        aoww_core::testkit::scenarios::tick_border_wars(&mut w);
        days += 1;
        if let Some(war) = w.war.conflicts.border_wars.first() {
            assert!(war.balance > before || war.balance == 1_000_000, "three divisions push one back every day");
            w.day += 1;
        }
    }
    assert!(w.war.conflicts.border_wars.is_empty(), "it ended");
    assert!(days >= 20, "not before minimum_duration_in_days");
    assert_eq!(w.state_owner[d], FRA, "change_state_after_war = no");
    // The French division took the attrition.
    assert!(w.divisions.iter().any(|x| x.owner == FRA && x.loc == defender_province && x.org < FULL));
}

#[test]
fn scripts_cancel_and_finalize_border_wars() {
    let mut w = world();
    let (a, d) = start(&mut w, "");
    let (ia, id) = (w.st.states[a].id, w.st.states[d].id);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("cancel_border_war = {{ attacker = {ia} defender = {id} dont_fire_events = yes }}")),
        GER,
    );
    assert!(w.war.conflicts.border_wars.is_empty());
    start(&mut w, "");
    // Vanilla names one state twice: the war that state is in.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("finalize_border_war = {{ attacker = {ia} defender = {ia} defender_win = yes }}")),
        GER,
    );
    assert!(w.war.conflicts.border_wars.is_empty());
    assert_eq!(w.state_owner[a], FRA, "the defender won and took the attacker's state");
    // A declared war between the two cancels it.
    let mut w = world();
    start(&mut w, "");
    declare_war(&mut w, CountryId(GER), CountryId(FRA));
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    assert!(w.war.conflicts.border_wars.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_border_war_defines_and_the_soviet_japanese_conflict() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!((d.border_war_victory, d.border_war_attrition, d.border_war_empty_days), (0.8, 0.1, 14));
    // The game's Soviet-Japanese border conflict states (1028 Soviet, 408 Manchukuo/Japan side).
    let (sov, jap) = (data.tag("SOV").unwrap(), data.tag("JAP").unwrap());
    let s1028 = aoww_core::script::state_by_id(&w, 1028).unwrap();
    let s408 = aoww_core::script::state_by_id(&w, 408).unwrap();
    let (o1, o2) = (w.state_owner[s1028], w.state_owner[s408]);
    assert!(o1 != o2);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "start_border_war = { change_state_after_war = no combat_width = 80 minimum_duration_in_days = 14 attacker = { state = 1028 num_provinces = 4 on_win = japan_border_conflict.2 on_lose = japan_border_conflict.3 on_cancel = japan_border_conflict.4 } defender = { state = 408 num_provinces = 4 on_win = japan_border_conflict.2 on_lose = japan_border_conflict.3 on_cancel = japan_border_conflict.4 } }",
        ),
        sov,
    );
    assert_eq!(w.war.conflicts.border_wars.len(), 1);
    let _ = jap;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("cancel_border_war = { defender = 408 attacker = 1028 }"), sov);
    assert!(w.war.conflicts.border_wars.is_empty());
    // on_cancel queued the game's events for both countries.
    let cancel = w.st.events.index.get("japan_border_conflict.4").copied();
    assert!(cancel.is_some());
    assert_eq!(w.event_queue.pending_events.iter().filter(|e| Some(e.1) == cancel).count(), 2);
}

#[test]
fn land_border_scores_use_character_conditions_and_available_generals() {
    let mut w = leaders_world();
    w.people.character_flags[0].insert("preferred_border_general".into());
    let score = script(
        "base = 1 modifier = { skill > 3 factor = 5 } modifier = { has_character_flag = preferred_border_general add = 20 } modifier = { unsupported_border_condition = yes factor = 10000 }",
    );
    assert_eq!(aoww_core::testkit::scenarios::select_border_war_leader(&w, CountryId(GER), Some(&score), GER), Some(0));
    assert_eq!(
        aoww_core::testkit::scenarios::select_border_war_leader(
            &w,
            CountryId(GER),
            Some(&script("base = 1 modifier = { skill > 3 factor = 5 }")),
            GER
        ),
        Some(1)
    );
    assert_eq!(aoww_core::testkit::scenarios::select_border_war_leader(&w, CountryId(GER), Some(&script("base = 0")), GER), None);
    assert_eq!(aoww_core::testkit::scenarios::select_border_war_leader(&w, CountryId(u16::MAX), None, GER), None);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(GER), name: "Reserved".into() })],
    );
    let army = w.army_command.armies.last().unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(GER), army_id: army, general: Some(0) })],
    );
    start_scored(&mut w, "base = 1 modifier = { has_character_flag = preferred_border_general factor = 100 }");
    assert_eq!(w.war.conflicts.border_wars[0].attacker.leader, Some(1), "assigned generals and field marshals are excluded");
    assert_eq!(w.war.conflicts.border_wars[0].defender.leader, Some(3));
    assert!(aoww_core::testkit::scenarios::character_in_border_war(&w, 1));
    assert!(!aoww_core::testkit::scenarios::character_in_border_war(&w, 0));
    assert_eq!(character_scope_trigger(&w, &script("is_border_war = yes"), GER, 1), Some(true));
    assert_eq!(
        aoww_core::testkit::scenarios::select_border_war_leader(&w, CountryId(GER), None, GER),
        None,
        "both available generals are now reserved"
    );
}

#[test]
fn border_wounded_status_scales_skill_bonus_without_changing_commander_identity() {
    let mut w = leaders_world();
    let (a, d) = start_scored(&mut w, "base = 1 modifier = { skill > 3 factor = 5 }");
    clear(&mut w, GER, a);
    clear(&mut w, FRA, d);
    garrison(&mut w, GER, a, 1);
    garrison(&mut w, FRA, d, 1);
    let side = w.war.conflicts.border_wars[0].attacker.clone();
    let leader = side.leader.unwrap();
    let healthy = border_war_power(&w, &side, 80).0;
    let mut none = side.clone();
    none.leader = None;
    let plain = border_war_power(&w, &none, 80).0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).traits.insert(
        "wounded".into(),
        aoww_world::border_war_traits::BorderWarTraitDef {
            personal_modifiers: BTreeMap::from([("skill_bonus_factor".into(), -0.5)]),
            ..Default::default()
        },
    );
    let character = w.people.character_data.characters[leader as usize].id.clone();
    w.people.traits_added.entry(character.clone()).or_default().push("wounded".into());
    let injured = border_war_power(&w, &side, 80).0;
    assert!((injured - plain - (healthy - plain) * 0.5).abs() < 1e-6);
    assert_eq!(w.war.conflicts.border_wars[0].attacker.leader, Some(leader));
    w.people.traits_added.get_mut(&character).unwrap().clear();
    assert_eq!(border_war_power(&w, &side, 80).0, healthy);
}

#[test]
fn land_border_selected_skill_changes_power_and_balance() {
    let mut w = leaders_world();
    let (a, d) = start_scored(&mut w, "base = 1 modifier = { skill > 3 factor = 5 }");
    clear(&mut w, GER, a);
    clear(&mut w, FRA, d);
    garrison(&mut w, GER, a, 1);
    garrison(&mut w, FRA, d, 1);
    w.war.conflicts.border_wars[0].defender.leader = None;
    let selected = w.war.conflicts.border_wars[0].attacker.clone();
    let commanded = border_war_power(&w, &selected, 80).0;
    let mut uncommanded = selected.clone();
    uncommanded.leader = None;
    let plain = border_war_power(&w, &uncommanded, 80).0;
    assert!(commanded > plain, "selected commander actually contributes attack and defence");
    aoww_core::testkit::scenarios::add_leader_skill(&mut w, 1, 0, 2);
    assert!(border_war_power(&w, &selected, 80).0 > commanded, "earned skill is effective immediately");
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    assert!(w.war.conflicts.border_wars[0].balance > 0, "equal garrisons shift toward the better commanded side");
}

#[test]
fn land_border_combat_teaches_only_engaged_commanders() {
    let mut w = leaders_world();
    let (a, d) = start_scored(&mut w, "base = 1 modifier = { skill > 3 factor = 5 }");
    clear(&mut w, GER, a);
    clear(&mut w, FRA, d);
    garrison(&mut w, GER, a, 1);
    garrison(&mut w, FRA, d, 1);
    let id = w.divisions.iter().find(|x| x.owner == GER && x.loc == battlefield_province(&w, a)).unwrap().id;
    let before = w.divisions.iter().find(|x| x.id == id).unwrap().exp;
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    assert!(w.people.leader_progress.iter().any(|p| p.character == 1 && p.xp > 0));
    assert!(w.people.leader_progress.iter().any(|p| p.character == 3 && p.xp > 0));
    assert!(!w.people.leader_progress.iter().any(|p| p.character == 0 || p.character == 2));
    assert!(w.divisions.iter().find(|x| x.id == id).unwrap().exp > before);
    let progress: Vec<_> = w.people.leader_progress.iter().map(|p| (p.character, p.xp, p.ups, p.extra)).collect();
    clear(&mut w, FRA, d);
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    assert_eq!(
        w.people.leader_progress.iter().map(|p| (p.character, p.xp, p.ups, p.extra)).collect::<Vec<_>>(),
        progress,
        "facing an empty state grants no combat experience"
    );
}

#[test]
fn land_border_lend_lease_arrival_earns_donor_xp_only_in_actual_combat() {
    let mut w = world();
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.equipment.stockpiles.fill([0; KINDS]);
    w.equipment.captured.fill([0; KINDS]);
    w.experience.army_experience.fill(0);
    w.equipment.stockpiles[3][0] = 10_000;
    // France can receive an actual shipment while fighting England; Germany remains at peace
    // with France, as required for their separate border conflict.
    declare_war(&mut w, CountryId(FRA), CountryId(2));
    aoww_core::sim::lend_lease::start_lend_lease(
        &mut w,
        CountryId(3),
        CountryId(FRA),
        &[LendLeaseLine { kind: EquipmentType::InfantryWeapons as u8, amount: 2000, monthly: true, ..Default::default() }],
    )
    .unwrap();
    aoww_core::sim::lend_lease::tick_lend_lease(&mut w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::CancelLendLease { owner: CountryId(3), target: FRA })],
    );
    assert!(
        w.commerce
            .lend_lease
            .lend_lease_origins
            .iter()
            .any(|p| p.receiver == FRA && p.kind == 0 && p.origins.iter().any(|o| o.sender == 3 && o.ppm > 0))
    );
    let (a, d) = start(&mut w, "change_state_after_war = no minimum_duration_in_days = 100");
    let __prov_a = battlefield_province(&w, a);
    let mut attacker = aoww_core::testkit::equipment::new_division(&mut w, CountryId(GER), __prov_a, DivisionKind::Infantry, 0);
    let __prov_d = battlefield_province(&w, d);
    let mut defender = aoww_core::testkit::equipment::new_division(&mut w, CountryId(FRA), __prov_d, DivisionKind::Infantry, 0);
    attacker.org = FULL;
    defender.org = FULL;
    let issued = aoww_core::sim::equipment_readiness::division_equipment_held(&w, &defender)[0];
    assert!(issued > 0 && issued <= w.equipment.stockpiles[FRA as usize][0]);
    w.equipment.stockpiles[FRA as usize][0] -= issued;
    w.divisions = vec![attacker, defender];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).lend_lease_field_experience_scale = 0.1;
    let mut empty = w.clone();
    empty.divisions.retain(|d| d.owner != GER);
    aoww_core::testkit::scenarios::tick_border_wars(&mut empty);
    assert_eq!(empty.experience.army_experience[3], 0, "facing an empty border state is not combat exposure");
    let mut regular = w.clone();
    regular.army_command.front_line = vec![defender.id];
    aoww_core::testkit::scenarios::tick_border_wars(&mut regular);
    assert_eq!(regular.experience.army_experience[3], 0, "ordinary front-line participants cannot receive another abstract combat day");
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    assert!(w.experience.army_experience[3] > 0, "actual delivered and issued rifles fighting a border war credit their donor");
    assert!(w.commerce.lend_lease.lend_leases.is_empty(), "ending the agreement preserves credit for already delivered equipment");
}

#[test]
fn land_border_recruits_and_roles_are_rechecked_and_end_releases_leader() {
    let mut w = leaders_world();
    let (a, d) = start_scored(&mut w, "base = 1");
    assert!(aoww_core::testkit::scenarios::character_in_border_war(&w, 0));
    w.people.characters[GER as usize].remove("test_border_general_0");
    assert!(!aoww_core::testkit::scenarios::character_in_border_war(&w, 0));
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    assert_eq!(w.war.conflicts.border_wars[0].attacker.leader, None);
    let (ia, id) = (w.st.states[a].id, w.st.states[d].id);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("cancel_border_war = {{ attacker = {ia} defender = {id} dont_fire_events = yes }}")),
        GER,
    );
    assert!(!aoww_core::testkit::scenarios::character_in_border_war(&w, 3));
    assert_eq!(aoww_core::testkit::scenarios::select_border_war_leader(&w, CountryId(FRA), None, FRA), Some(3));
}

#[test]
fn land_border_invalid_saved_commander_is_rejected() {
    let mut w = leaders_world();
    start_scored(&mut w, "base = 1");
    w.war.conflicts.border_wars[0].attacker.leader = Some(3);
    // The current writer validates the commander itself.
    assert!(encode(&w).unwrap_err().contains("border war commander"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn land_border_real_score_and_skill_tables_select_an_actual_general() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();
    let a = w.state_owner.iter().position(|&c| c == ger).unwrap();
    let d = w.state_owner.iter().position(|&c| c == fra).unwrap();
    let score = script("base = 1 modifier = { skill > 2 factor = 5 } modifier = { skill > 3 factor = 10 }");
    let selected = aoww_core::testkit::scenarios::select_border_war_leader(&w, CountryId(ger), Some(&score), ger)
        .expect("installed Germany has an available corps commander");
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, selected), ger);
    assert_eq!(w.people.character_data.characters[selected as usize].leader.as_ref().unwrap().rank, "corps_commander");
    let root = aoww_core::testkit::game_dir().unwrap();
    let original = std::fs::read_to_string(root.join("common/decisions/PRC.txt")).unwrap();
    assert!(original.contains("leader_score = {") && original.contains("skill > 3"));
    let skills = std::fs::read_to_string(root.join("common/unit_leader/00_attack_skills.txt")).unwrap();
    assert!(skills.contains("offence = 0.025"));
    let __s = script(&format!(
        "start_border_war = {{ change_state_after_war = no attacker = {{ state = {} leader_score = {{ base = 1 modifier = {{ skill > 2 factor = 5 }} modifier = {{ skill > 3 factor = 10 }} }} }} defender = {{ state = {} }} }}",
        w.st.states[a].id, w.st.states[d].id
    ));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &__s, ger);
    assert_eq!(w.war.conflicts.border_wars[0].attacker.leader, Some(selected));
    assert!(aoww_core::testkit::scenarios::character_in_border_war(&w, selected));
}
