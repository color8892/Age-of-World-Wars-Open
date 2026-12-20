//! Draft regressions, NOT_RUN: root owns the centralized validation queue.
use aoww_core::sim::NONE;
use aoww_core::sim::{ArmyAbilityScope, BattlePlan, Command, CountryId, LineKind};
use aoww_core::testkit::contracts::reconcile_leader_sickness;
use aoww_core::testkit::contracts::state_leader_sickness;
use aoww_core::testkit::contracts::tick_leader_sickness;
use aoww_core::testkit::contracts::unit_leader_skill_bonus_factor;
use aoww_core::testkit::diplomacy::free_dynamic_country;
use aoww_core::testkit::scenarios::activate_army_ability;
use aoww_core::testkit::scenarios::capture_army_leader;
use aoww_core::testkit::scenarios::character_scope_trigger;
use aoww_core::testkit::scenarios::deploy_army_hq;
use aoww_core::testkit::scenarios::inherit_civil_war_loser;
use aoww_core::testkit::scenarios::tick_timed_unit_leader_traits;
use aoww_core::testkit::scenarios::unit_leader_has_ability;
use aoww_core::testkit::script;
use aoww_core::{pdx::Script, save::Bin, sim::World};
use std::sync::Arc;
fn source(chance: &str, threshold: &str, days: &str, immune: &str) -> Script {
    script(&format!(
        "limit = {{ check_variable = {{ random < {chance} }} NOT = {{ has_trait = sick }} set_temp_variable = {{ temp = sum_unit_terrain_modifier@sickness_chance }} divide_temp_variable = {{ temp = num_units }} check_variable = {{ temp > {threshold} }} NOT = {{ has_unit_leader_flag = recently_sick }} }} add_timed_unit_leader_trait = {{ trait = sick days = {days} }} set_unit_leader_flag = {{ flag = recently_sick value = 1 days = {immune} }}"
    ))
}
fn fixture() -> (World, u32, ArmyAbilityScope) {
    let (w, ch) = aoww_core::testkit::leader_sickness_world();
    let scope = ArmyAbilityScope::Army(w.army_command.armies.iter().find(|a| a.general == Some(ch)).unwrap().id);
    (w, ch, scope)
}
fn roundtrip(w: &World) -> World {
    let path = aoww_core::testkit::TempSave::new("leader-sickness");
    aoww_core::sim::save_state::save_to(w, &path).expect("source fixture must be a valid complete save");
    let bytes = std::fs::read(&path).unwrap();
    let mut loaded = w.clone();
    loaded.people.leader_sickness = Default::default();
    loaded.people.timed_unit_leader_traits.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).expect("complete Header and loaded-state validation");
    aoww_core::sim::save_state::save_to(&loaded, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(w));
    loaded
}
#[test]
fn source_rule_boundaries_and_malformed_probability_are_explicit() {
    for chance in ["0", "0.02", "1"] {
        let r = parse_rule(&source(chance, "0.75", "30", "180")).unwrap();
        assert_eq!(r.sick_days, 30);
        assert_eq!(r.immunity_days, 180);
    }
    for (chance, threshold, days, immune) in [
        ("-1", "0.75", "30", "180"),
        ("1.01", "0.75", "30", "180"),
        ("nan", "0.75", "30", "180"),
        ("0.02", "nan", "30", "180"),
        ("0.02", "0.75", "0", "180"),
        ("0.02", "0.75", "1.5", "180"),
    ] {
        assert!(parse_rule(&source(chance, threshold, days, immune)).is_err());
    }
    assert!(parse_rule(&script("limit = { random = 1 } ")).is_err());
}
#[test]
fn actual_daily_source_creates_timed_trait_reduces_combat_skill_and_blocks_abilities() {
    let (mut w, ch, scope) = fixture();
    roundtrip(&w);
    let before = w.divisions.iter().find(|d| d.army as u32 == scope.id()).unwrap().leader_attack;
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "glider_planes").is_ok());
    tick_leader_sickness(&mut w);
    let health = aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap();
    assert!(health.sick && health.cannot_use_abilities);
    assert_eq!(health.skill_bonus_factor, 0.5);
    assert_eq!(health.sick_hours_left, Some(48));
    assert!(w.divisions.iter().find(|d| d.army as u32 == scope.id()).unwrap().leader_attack < before);
    assert!(
        aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "glider_planes")
            .unwrap_err()
            .to_string()
            .contains("sick")
    );
    assert_eq!(character_scope_trigger(&w, &script("has_unit_leader_flag = recently_sick"), 0, ch), Some(true));
    aoww_core::testkit::assert_world_unchanged!(w, tick_leader_sickness(&mut w));
    roundtrip(&w);
}
#[test]
fn recovery_is_exact_and_immunity_does_not_refresh_or_regrant() {
    let (mut w, ch, scope) = fixture();
    tick_leader_sickness(&mut w);
    let row = w.people.leader_sickness.episodes.iter().find(|r| r.character == ch).unwrap().clone();
    w.event_queue.script_military_hour = Some(47);
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&w, ch, "sick"));
    tick_timed_unit_leader_traits(&mut w, 47);
    assert!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().cannot_use_abilities);
    w.day = 2;
    w.event_queue.script_military_hour = Some(48);
    tick_timed_unit_leader_traits(&mut w, 48);
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&w, ch, "sick"));
    assert_eq!(unit_leader_skill_bonus_factor(&w, ch), 1.0);
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "glider_planes").is_ok());
    tick_leader_sickness(&mut w);
    assert_eq!(w.people.leader_sickness.episodes.iter().find(|r| r.character == ch).unwrap(), &row);
    w.day = 4;
    w.event_queue.script_military_hour = Some(96);
    tick_leader_sickness(&mut w);
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&w, ch, "sick"));
    assert_eq!(w.people.leader_sickness.episodes.iter().find(|r| r.character == ch).unwrap().started_hour, 96);
}
#[test]
fn zero_probability_threshold_and_actual_paid_ability_reduce_disease_probability() {
    let (mut w, ch, scope) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).sickness.as_mut().unwrap().daily_chance = 0.0;
    tick_leader_sickness(&mut w);
    assert!(w.people.leader_sickness.episodes.is_empty());
    {
        let c = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
        c.sickness.as_mut().unwrap().daily_chance = 1.0;
        for value in c.sickness.as_mut().unwrap().terrain.values_mut() {
            *value = 0.75;
        }
    }
    w.day = 1;
    tick_leader_sickness(&mut w);
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().daily_probability, Some(0.0));
    assert!(w.people.leader_sickness.episodes.is_empty());
    {
        let c = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
        for value in c.sickness.as_mut().unwrap().terrain.values_mut() {
            *value = 1.0;
        }
        c.abilities.get_mut("glider_planes").unwrap().modifiers.insert("sickness_chance".into(), -1.0);
    }
    let expected_cost =
        aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "glider_planes").unwrap().cost_cp;
    assert!(expected_cost > 0);
    let cp = w.experience.command_power[0];
    activate_army_ability(&mut w, CountryId(0), scope, "glider_planes").unwrap();
    assert_eq!(w.experience.command_power[0], cp - expected_cost);
    w.day = 2;
    w.event_queue.script_military_hour = Some(48);
    tick_leader_sickness(&mut w);
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().exposure, Some(0.0));
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().daily_probability, Some(0.0));
    assert!(w.people.leader_sickness.episodes.is_empty());
}
#[test]
fn effective_deployed_hospital_crosses_the_native_threshold_but_missing_root_does_not() {
    let (mut w, scope, tid, division) = aoww_core::testkit::hq::fixture();
    let ch = aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(0), scope).unwrap();
    let exposure_terrain = w.st.map.defs.iter().map(|p| (p.terrain.clone(), 1.0)).collect();
    {
        let st = Arc::make_mut(&mut w.st);
        let units = Arc::make_mut(&mut st.unit_data);
        units.sub_units.insert(
            "hq_field_hospital".into(),
            aoww_core::units_data::SubUnit {
                name: "hq_field_hospital".into(),
                group: "support".into(),
                is_support: true,
                allow_in_army_hq: Some(true),
                allow_in_non_army_hq: Some(false),
                manpower: 200,
                need: [("support_equipment".into(), 10)].into(),
                deployed_leader_modifiers: [("sickness_chance".into(), -0.25)].into(),
                ..Default::default()
            },
        );
        Arc::make_mut(&mut st.border_war_traits).sickness = Some(LeaderSicknessRules {
            daily_chance: 1.0,
            exposure_threshold: 0.75,
            sick_days: 30,
            immunity_days: 180,
            terrain: exposure_terrain,
        });
    }
    w.training_state.templates[0][tid as usize].set_extra_support_named("hq_field_hospital", true).unwrap();
    w.equipment.stockpiles[0].fill(10_000);
    w.pools.manpower[0] = 100_000;
    let at = w.capital[0];
    w.army_command.battle_plans.push(BattlePlan {
        id: 77,
        owner: 0,
        kind: LineKind::Front,
        path: vec![at.raw()],
        divisions: vec![division],
        ..Default::default()
    });
    deploy_army_hq(&mut w, CountryId(0), scope, tid, at.raw()).unwrap();
    let ready = w.army_command.army_hq_deployments[0].ready_hour;
    w.day = (ready / 24) as u32;
    w.event_queue.script_military_hour = Some(ready);
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().exposure, Some(0.75));
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().daily_probability, Some(0.0));
    w.army_command.battle_plans.clear();
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().exposure, Some(1.0));
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().daily_probability, Some(1.0));
}
#[test]
fn unassigned_dead_zero_strength_captured_and_wrong_identity_do_not_roll() {
    let (mut dead, _, _) = fixture();
    dead.alive[0] = false;
    tick_leader_sickness(&mut dead);
    assert!(dead.people.leader_sickness.episodes.is_empty());
    let (mut w, _, _) = fixture();
    w.army_command.armies.clear();
    w.army_command.army_groups.clear();
    tick_leader_sickness(&mut w);
    assert!(w.people.leader_sickness.episodes.is_empty());
    assert!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, u32::MAX).is_none());
    let (mut w, _, _) = fixture();
    for d in &mut w.divisions {
        d.strength = 0;
    }
    tick_leader_sickness(&mut w);
    assert!(w.people.leader_sickness.episodes.is_empty());
    let (mut w, ch, _) = fixture();
    w.wars.declare(0, 1);
    capture_army_leader(&mut w, ch, 1, None).unwrap();
    tick_leader_sickness(&mut w);
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&w, ch, "sick"));
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().daily_probability, Some(0.0));
}
#[test]
fn permanent_removal_cleans_disease_and_timed_trait_without_affecting_other_leaders() {
    let (mut w, ch, _) = fixture();
    tick_leader_sickness(&mut w);
    let key = w.people.character_data.characters[ch as usize].id.clone();
    let other = w.people.leader_sickness.episodes.iter().find(|r| r.character != ch).unwrap().clone();
    assert!(aoww_core::testkit::scenarios::retire_character_fully(&mut w, 0, &key));
    assert!(w.people.leader_sickness.episodes.iter().all(|r| r.character != ch));
    assert!(w.people.timed_unit_leader_traits.iter().all(|r| r.character != ch || r.name != "sick"));
    assert!(w.people.leader_sickness.episodes.contains(&other));
    roundtrip(&w);
    let (mut w, ch, _) = fixture();
    tick_leader_sickness(&mut w);
    assert!(aoww_core::testkit::contracts::set_leader_role(&mut w, ch, 0));
    assert!(w.people.leader_sickness.episodes.iter().all(|r| r.character != ch));
}
#[test]
fn civil_war_and_inheritance_keep_real_character_episode_and_do_not_reroll_that_day() {
    let (mut w, ch, _) = fixture();
    // This synthetic ability fixture normally has only GER/POL, so prepare a
    // genuinely free D01 slot using the civil-war fixture's existing cleanup.
    {
        let st = Arc::make_mut(&mut w.st);
        assert_eq!(st.tags[1], "POL");
        assert_eq!(st.tag_lookup.remove("POL"), Some(1));
        st.tags[1] = "D01".into();
        assert_eq!(st.tag_lookup.insert("D01".into(), 1), None);
    }
    aoww_core::testkit::evacuation::evacuate_into(&mut w, 1, 0);
    assert_eq!(free_dynamic_country(&w), Some(1));
    assert!(w.state_owner.iter().filter(|&&owner| owner == 0).count() >= 2);
    assert!(w.capital[0] != u32::MAX && w.controller[w.capital[0].index()] == 0);
    assert!(w.divisions.iter().any(|d| d.owner == 0 && d.strength > 0));
    roundtrip(&w);
    tick_leader_sickness(&mut w);
    let row = w.people.leader_sickness.episodes.iter().find(|r| r.character == ch).unwrap().clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), 0);
    let rebel = w.war.conflicts.civil_wars.last().expect("actual civil war").revolter;
    assert_eq!(rebel, 1);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), rebel, "the real leader moved with the rebellion");
    reconcile_leader_sickness(&mut w);
    assert_eq!(w.people.leader_sickness.episodes.iter().find(|r| r.character == ch), Some(&row));
    assert!(inherit_civil_war_loser(&mut w, 0, rebel));
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), 0, "the real leader returned through inheritance");
    tick_leader_sickness(&mut w);
    assert_eq!(w.people.leader_sickness.episodes.iter().find(|r| r.character == ch), Some(&row));
    roundtrip(&w);
}
#[test]
fn complete_header_saved_continuation_matches_one_and_eight_worker_daily_paths() {
    let (seed, _, _) = fixture();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut a = seed.clone();
    let mut b = seed;
    for day in 0..6 {
        one.install(|| aoww_core::sim::world_day::step_day(&mut a));
        eight.install(|| aoww_core::sim::world_day::step_day(&mut b));
        assert_eq!(aoww_core::sim::world_day::checksum(&a), aoww_core::sim::world_day::checksum(&b));
        assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
        if day == 0 || day == 2 {
            b = roundtrip(&b);
        }
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "installed native sickness source required")]
fn native_daily_hook_terrain_hospital_quinine_and_sick_effect_parameters_are_loaded() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let rules = load_rules(&root).unwrap().expect("native army leader sickness hook");
    assert_eq!((rules.daily_chance, rules.exposure_threshold, rules.sick_days, rules.immunity_days), (0.02, 0.75, 30, 180));
    for name in ["jungle", "marsh", "desert"] {
        assert_eq!(rules.terrain[name], 1.0);
    }
    let catalog = aoww_core::testkit::contracts::load_border_war_traits(&root).unwrap();
    assert_eq!(catalog.traits["sick"].personal_modifiers["skill_bonus_factor"], -0.5);
    assert_eq!(catalog.traits["sick"].personal_modifiers["cannot_use_abilities"], 1.0);
    assert_eq!(catalog.abilities["quinine"].modifiers["sickness_chance"], -1.0);
}

#[test]
fn malformed_daily_clock_or_character_identity_is_rejected() {
    let (mut w, _, _) = fixture();
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.item(&mut Some(w.day + 1));
    writer.vec(&mut vec![SicknessEpisode { character: u32::MAX, started_hour: 0, recovered_hour: 24, immune_until: 48 }]);
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    state_leader_sickness(&mut w, &mut reader);
    assert!(reader.done().is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native quinine definition required")]
fn native_quinine_country_flag_world_command_payment_and_daily_prevention() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let source = aoww_core::testkit::contracts::load_border_war_traits(&root).unwrap();
    let (mut w, ch, scope) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).abilities.insert("quinine".into(), source.abilities["quinine"].clone());
    assert!(!unit_leader_has_ability(&w, ch, "quinine"));
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "quinine").is_err());
    // Rejection is non-paying even through the actual player command route.
    let denied_cp = w.experience.command_power[0];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::ActivateArmyAbility {
            owner: CountryId(0),
            scope,
            ability: "quinine".into(),
        })],
    );
    assert_eq!(w.experience.command_power[0], denied_cp);
    assert!(!w.army_command.army_ability_activations.iter().any(|r| r.ability == "quinine"));
    w.script_vars.flags[0].insert("has_quinine".into());
    assert!(unit_leader_has_ability(&w, ch, "quinine"));
    assert_eq!(
        character_scope_trigger(&w, &source.abilities["quinine"].allowed, 1, ch),
        Some(true),
        "native OWNER must use owner 0 even with ROOT 1"
    );
    let plan = aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "quinine")
        .expect("native allowed and actual paid scope must admit quinine");
    let expected_cost = plan.cost_cp;
    assert!(expected_cost > 0);
    let cp = w.experience.command_power[0];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::ActivateArmyAbility {
            owner: CountryId(0),
            scope,
            ability: "quinine".into(),
        })],
    );
    assert_eq!(w.experience.command_power[0], cp - expected_cost);
    assert!(w.army_command.army_ability_activations.iter().any(|r| r.ability == "quinine"));
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().daily_probability, Some(0.0));
    tick_leader_sickness(&mut w);
    assert!(w.people.leader_sickness.episodes.is_empty());
    roundtrip(&w);
    w.script_vars.flags[0].remove("has_quinine");
    assert!(!unit_leader_has_ability(&w, ch, "quinine"));
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().daily_probability, Some(1.0));
}

#[test]
fn character_owner_uses_recruitment_country_without_rebinding_root_or_from() {
    let (mut w, ch, _) = fixture();
    assert!(w.script_vars.flags.len() >= 2);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), 0);
    w.script_vars.flags[0].insert("owner_only".into());
    w.script_vars.flags[1].insert("caller_only".into());
    w.event_queue.script_from = 1;
    w.event_queue.script_from_state = usize::MAX;
    let condition = script(
        "OWNER = { has_country_flag = owner_only ROOT = { has_country_flag = caller_only } FROM = { has_country_flag = caller_only } } ROOT = { has_country_flag = caller_only } FROM = { has_country_flag = caller_only }",
    );
    assert_eq!(character_scope_trigger(&w, &condition, 1, ch), Some(true));
    assert_eq!(character_scope_trigger(&w, &script("OWNER = { has_country_flag = caller_only }"), 1, ch), Some(false));
    // A ROOT flag must not accidentally satisfy an unowned character's OWNER.
    let id = w.people.character_data.characters[ch as usize].id.clone();
    w.people.characters[0].remove(&id);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), NONE);
    assert_eq!(character_scope_trigger(&w, &script("OWNER = { always = yes }"), 1, ch), Some(false));
    assert_eq!(
        character_scope_trigger(&w, &script("ROOT = { has_country_flag = caller_only } FROM = { has_country_flag = caller_only }"), 1, ch),
        Some(true)
    );
    assert_eq!(character_scope_trigger(&w, &script("OWNER = { always = yes }"), 1, u32::MAX), Some(false));
}

#[test]
fn script_permanent_status_trait_changes_refresh_combat_inputs_and_ability_immediately() {
    let (mut w, ch, scope) = fixture();
    let id = w.people.character_data.characters[ch as usize].id.clone();
    let combat = |w: &World| {
        w.divisions.iter().filter(|d| d.army as u32 == scope.id()).map(|d| (d.leader_attack, d.leader_defense)).collect::<Vec<_>>()
    };
    let before = combat(&w);
    assert!(!before.is_empty());
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "glider_planes").is_ok());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ add_unit_leader_trait = sick }}")), 0);
    let during = combat(&w);
    assert!(during.iter().zip(&before).all(|(a, b)| a.0 < b.0 && a.1 < b.1));
    assert_eq!(unit_leader_skill_bonus_factor(&w, ch), 0.5);
    assert!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().sick);
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "glider_planes").is_err());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ remove_unit_leader_trait = sick }}")), 0);
    assert_eq!(combat(&w), before);
    assert_eq!(unit_leader_skill_bonus_factor(&w, ch), 1.0);
    assert!(!aoww_core::sim::leader_sickness::leader_sickness_info(&w, ch).unwrap().sick);
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "glider_planes").is_ok());
    // The generic script add/remove path shares the same unit-leader consumer.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits)
        .traits
        .entry("skill_probe".into())
        .or_default()
        .personal_modifiers
        .insert("skill_bonus_factor".into(), 1.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ add_trait = {{ trait = skill_probe }} }}")), 0);
    assert!(combat(&w).iter().zip(&before).all(|(a, b)| a.0 > b.0 && a.1 > b.1));
    // Cache sentinels expose an unnecessary refresh on repeated or unrelated edits.
    for d in &mut w.divisions {
        if d.army as u32 == scope.id() {
            d.leader_attack += 7;
            d.leader_defense += 7;
        }
    }
    let unchanged = combat(&w);
    for effect in [
        "add_unit_leader_trait = skill_probe",
        "add_unit_leader_trait = unrelated_probe",
        "remove_unit_leader_trait = unrelated_probe",
        "remove_unit_leader_trait = never_owned",
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ {effect} }}")), 0);
        assert_eq!(combat(&w), unchanged, "unrelated/repeated edits must not refresh: {effect}");
    }
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ remove_trait = {{ trait = skill_probe }} }}")), 0);
    assert_eq!(combat(&w), before);
    roundtrip(&w);
}

use aoww_sim_politics::leader_sickness::{LeaderSicknessRules, SicknessEpisode, load_rules, parse_rule};
