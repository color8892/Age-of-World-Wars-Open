use aoww_core::save::Bin;
use aoww_core::sim::ArmyAbilityScope;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::KINDS;
use aoww_core::sim::NONE;
use aoww_core::sim::World;
use aoww_core::sim::equipment_refit::draw_template_equipment;
use aoww_core::testkit::scenarios::activate_army_ability;
use aoww_core::testkit::scenarios::army_abilities_valid;
use aoww_core::testkit::scenarios::army_ability_has_ready_hq;
use aoww_core::testkit::scenarios::army_hq_enables_ability;
use aoww_core::testkit::scenarios::deploy_army_hq;
use aoww_core::testkit::scenarios::redeploy_army_hq;
use aoww_core::testkit::scenarios::unit_leader_has_ability;
use aoww_core::testkit::scenarios::unit_leader_has_scoped_ability;
use aoww_core::testkit::scenarios::withdraw_army_hq;
use std::sync::Arc;

fn add_synthetic_hq_support(w: &mut World) {
    let units = Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data);
    units.sub_units.insert(
        "hq_field_hospital".into(),
        aoww_core::units_data::SubUnit {
            name: "hq_field_hospital".into(),
            group: "support".into(),
            is_support: true,
            allow_in_army_hq: Some(true),
            allow_in_non_army_hq: Some(false),
            enable_abilities: vec!["extra_medics".into()],
            required_dlc: vec!["Thunder at Our Gates".into()],
            manpower: 200,
            need: [("support_equipment".into(), 10)].into(),
            ..Default::default()
        },
    );
}

fn install_test_ability(w: &mut World) {
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits);
    catalog.abilities.insert(
        "extra_medics".into(),
        aoww_data::army_ability_data::ArmyAbilityDef {
            name: "ABILITY_EXTRA_MEDICS".into(),
            allowed: aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("is_border_war = no").0, &Default::default()),
            cost: 0.22,
            duration: 336,
            requires_deployed_hq: true,
            modifiers: [("casualty_trickleback".into(), 0.04)].into(),
            ..Default::default()
        },
    );
}

fn fullsave_roundtrip(w: &World) -> World {
    let mut file = Bin::writer();
    file.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut file);
    let mut resumed = w.clone();
    resumed.army_command.army_ability_activations.clear();
    aoww_core::testkit::decode_world(&mut resumed, file.written().unwrap()).unwrap();
    resumed
}

fn synthetic_hq_fixture(with_hospital: bool) -> (World, ArmyAbilityScope, u8, u32) {
    let (mut w, scope, template, division) = aoww_core::testkit::hq::fixture();
    add_synthetic_hq_support(&mut w);
    install_test_ability(&mut w);
    w.pools.manpower[0] = 10_000;
    w.equipment.stockpiles[0] = [10_000; KINDS];
    if with_hospital {
        w.training_state.templates[0][template as usize].set_extra_support_named("hq_field_hospital", true).unwrap();
    }
    (w, scope, template, division)
}

fn at_ready_hq(w: &mut World, scope: ArmyAbilityScope) -> u64 {
    let ready = w.army_command.army_hq_deployments.iter().find(|r| r.owner == 0 && r.scope == scope).unwrap().ready_hour;
    w.day = ready.div_ceil(24) as u32;
    w.event_queue.script_military_hour = Some(ready);
    ready
}

#[test]
fn selected_hq_support_unlocks_activation_through_paid_lifecycle_without_trait_grant() {
    let (mut w, scope, template, _) = synthetic_hq_fixture(true);
    let commander = aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(0), scope).unwrap();
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"), "the fixture grants no trait unlock");
    assert!(w.training_state.templates[0][template as usize].sub_units().contains(&("hq_field_hospital", 1)));
    let hoisted = w.capital[0].raw();
    let division = deploy_army_hq(&mut w, CountryId(0), scope, template, hoisted).unwrap();
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"), "the deployed HQ is not ready yet");
    assert!(
        aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), scope, "extra_medics")
            .unwrap_err()
            .to_string()
            .contains("ready HQ")
    );

    let ready = at_ready_hq(&mut w, scope);
    assert!(unit_leader_has_ability(&w, commander, "extra_medics"));
    let cp = w.experience.command_power[0];
    activate_army_ability(&mut w, CountryId(0), scope, "extra_medics").unwrap();
    assert_eq!(
        w.experience.command_power[0],
        cp - aoww_core::sim::army_abilities::army_ability_cost(&w, CountryId(0), scope, "extra_medics").unwrap()
    );
    assert!(w.army_command.army_ability_activations.iter().any(|r| r.owner == 0 && r.scope == scope && r.commander == commander));
    let active =
        w.army_command.army_ability_activations.iter().find(|r| r.owner == 0 && r.scope == scope && r.ability == "extra_medics").unwrap();
    assert_eq!(
        aoww_core::sim::army_abilities::army_ability_strength(&w, active, ready),
        1.0,
        "the paid source remains valid while its HQ provider remains active"
    );
    assert!(w.divisions.iter().any(|d| d.id == division));

    withdraw_army_hq(&mut w, CountryId(0), scope).unwrap();
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"), "withdrawal ends future activation access");
    assert!(
        w.army_command.army_ability_activations.is_empty(),
        "the existing source-validity contract ends a paid record when its only HQ source withdraws"
    );
    w.event_queue.script_military_hour = None;
    let resumed = fullsave_roundtrip(&w);
    assert!(army_abilities_valid(&resumed), "withdrawal reconciles the paid ability ledger before a full save");
    assert!(resumed.army_command.army_ability_activations.is_empty());
}

#[test]
fn hq_unlock_rejects_missing_support_wrong_commander_unready_dead_and_withdrawing_sources() {
    let (mut w, scope, template, _) = synthetic_hq_fixture(false);
    let commander = aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(0), scope).unwrap();
    let hoisted = w.capital[0].raw();
    let id = deploy_army_hq(&mut w, CountryId(0), scope, template, hoisted).unwrap();
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"), "an HQ without the company does not unlock it");

    w.training_state.templates[0][template as usize].set_extra_support_named("hq_field_hospital", true).unwrap();
    assert!(unit_leader_has_ability(&w, commander, "extra_medics"));
    assert!(
        !army_hq_enables_ability(&w, CountryId(1), scope, commander, "extra_medics", 72),
        "the unlock is owned by the deploying country"
    );
    assert!(!unit_leader_has_ability(
        &w,
        aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(0), ArmyAbilityScope::Group(w.army_command.army_groups[0].id))
            .unwrap(),
        "extra_medics"
    ));

    w.army_command.army_hq_deployments.iter_mut().find(|r| r.division == id).unwrap().ready_hour = 73;
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"), "a future-ready deployment grants nothing");
    let record = w.army_command.army_hq_deployments.iter_mut().find(|r| r.division == id).unwrap();
    record.ready_hour = 72;
    record.withdraw_hour = Some(144);
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"), "withdrawal closes the unlock source immediately");
    w.army_command.army_hq_deployments.iter_mut().find(|r| r.division == id).unwrap().withdraw_hour = None;
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 0;
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"), "a destroyed HQ grants nothing");
}

#[test]
fn same_commander_hq_unlock_is_scoped_even_when_one_commander_controls_two_ready_hqs() {
    let (mut w, scope, template, _) = synthetic_hq_fixture(true);
    let commander = aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(0), scope).unwrap();
    let hoisted = w.capital[0].raw();
    let _primary = deploy_army_hq(&mut w, CountryId(0), scope, template, hoisted).unwrap();
    at_ready_hq(&mut w, scope);

    let other_scope = ArmyAbilityScope::Army(scope.id() + 1000);
    let other_army = {
        let mut army = w.army_command.armies.iter().find(|a| a.owner == 0 && a.id == scope.id()).unwrap().clone();
        army.id = other_scope.id();
        army.divisions.clear();
        w.army_command.armies.push(army);
        other_scope.id()
    };
    let mut bare = w.training_state.templates[0][template as usize].clone();
    bare.set_extra_support_named("hq_field_hospital", false).unwrap();
    bare.id = w.training_state.next_template_id;
    w.training_state.next_template_id += 1;
    let bare_template = w.training_state.templates[0].len() as u8;
    w.training_state.templates[0].push(bare);
    let __cap = w.capital[0].raw();
    let mut hq = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), __cap, DivisionKind::Infantry, bare_template);
    hq.army = other_army as u16;
    let hq_id = hq.id;
    w.divisions.push(hq);
    w.army_command.armies.iter_mut().find(|a| a.owner == 0 && a.id == other_army).unwrap().divisions.push(hq_id);
    w.army_command.army_hq_deployments.push(aoww_core::sim::army_hq::ArmyHqDeployment {
        owner: 0,
        commander,
        scope: other_scope,
        division: hq_id,
        started_hour: 0,
        ready_hour: 0,
        withdraw_hour: None,
        proximity: 1,
        root_order: u32::MAX,
    });

    assert!(army_ability_has_ready_hq(&w, CountryId(0), other_scope, 72));
    assert!(unit_leader_has_ability(&w, commander, "extra_medics"), "the character query may report an unlock from either command");
    assert!(!unit_leader_has_scoped_ability(&w, CountryId(0), other_scope, commander, "extra_medics"));
    assert!(
        aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(0), other_scope, "extra_medics")
            .unwrap_err()
            .to_string()
            .contains("not unlocked"),
        "a ready HQ in another command cannot supply this activation's unlock"
    );
}

#[test]
fn paid_hq_unlock_redeployment_reconciles_before_full_save() {
    let (mut w, scope, template, _) = synthetic_hq_fixture(true);
    let hoisted = w.capital[0].raw();
    let id = deploy_army_hq(&mut w, CountryId(0), scope, template, hoisted).unwrap();
    let ready = at_ready_hq(&mut w, scope);
    activate_army_ability(&mut w, CountryId(0), scope, "extra_medics").unwrap();

    let __cap = w.capital[0].raw();
    let mut target = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), __cap, DivisionKind::Infantry, template);
    target.army = NONE;
    let target_id = target.id;
    let template_data = w.training_state.templates[0][template as usize].clone();
    w.pools.manpower[0] -= template_data.hq_manpower(&w.st.unit_data);
    for (slot, count) in template_data.equipment_costs_from(&w.st.unit_data).into_iter().enumerate() {
        let (_, lots) = draw_template_equipment(&mut w, 0, template, slot, count, true);
        aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, target_id, target.strength, lots);
    }
    w.divisions.push(target);
    redeploy_army_hq(&mut w, CountryId(0), scope, target_id).unwrap();
    assert_eq!(w.army_command.army_hq_deployments.iter().find(|r| r.division == target_id).unwrap().ready_hour, ready + 360);
    assert!(
        w.army_command.army_ability_activations.is_empty(),
        "redeployment's not-ready HQ no longer supports the prior activation source"
    );
    assert!(!unit_leader_has_ability(
        &w,
        aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(0), scope).unwrap(),
        "extra_medics"
    ));
    assert!(w.divisions.iter().any(|d| d.id == id), "the prior physical HQ division survives redeployment");
    w.event_queue.script_military_hour = None;
    let resumed = fullsave_roundtrip(&w);
    assert!(army_abilities_valid(&resumed));
    assert!(resumed.army_command.army_ability_activations.is_empty());
}

#[test]
fn paid_hq_unlock_template_support_removal_command_reconciles_before_full_save() {
    let (mut w, scope, template, _) = synthetic_hq_fixture(true);
    let hoisted = w.capital[0].raw();
    deploy_army_hq(&mut w, CountryId(0), scope, template, hoisted).unwrap();
    at_ready_hq(&mut w, scope);
    activate_army_ability(&mut w, CountryId(0), scope, "extra_medics").unwrap();

    let mut edited = w.training_state.templates[0][template as usize].clone();
    edited.set_extra_support_named("hq_field_hospital", false).unwrap();
    w.experience.army_experience[0] = 100_000;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::UpdateTemplate { owner: CountryId(0), index: template, template: edited })],
    );
    assert!(
        !w.training_state.templates[0][template as usize].has_extra_support("hq_field_hospital"),
        "the actual template edit command removed the unlock provider"
    );
    assert!(
        w.army_command.army_ability_activations.is_empty(),
        "apply_commands reconciles a paid activation after its provider is removed"
    );
    w.event_queue.script_military_hour = None;
    let resumed = fullsave_roundtrip(&w);
    assert!(army_abilities_valid(&resumed));
    assert!(resumed.army_command.army_ability_activations.is_empty());
}

#[test]
fn unit_loader_preserves_repeated_enable_ability_entries() {
    static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!(
        "aoww-enable-ability-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("units.txt"),
        r#"
        sub_units = {
            hq_probe = {
                enable_ability = { extra_medics extra_medics }
                enable_ability = { rotating_reserves }
            }
        }
    "#,
    )
    .unwrap();
    let loaded = aoww_core::units_data::load(&root);
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(
        loaded.get("hq_probe").unwrap().enable_abilities,
        vec!["extra_medics".to_owned(), "extra_medics".to_owned(), "rotating_reserves".to_owned()]
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed unit, ability, and define data")]
fn native_hq_support_unlock_uses_real_sources_real_hq_layout_and_full_save() {
    let dir = aoww_core::testkit::game_dir().expect("AOWW_REQUIRE_DATA or real-data-tests requires the installed game");
    let (mut w, scope, template, _) = aoww_core::testkit::hq::fixture();
    let mut units = aoww_core::units_data::load(&dir.join("common/units"));
    let native_defines = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    units.armor_vs_average = native_defines.armor_vs_average;
    units.pen_vs_average = native_defines.pen_vs_average;
    for (unit, ability) in [
        ("hq_engineer", "deeper_dig_in"),
        ("hq_recon", "defense_in_depth"),
        ("hq_field_hospital", "extra_medics"),
        ("hq_logistics", "front_overrun"),
        ("hq_signal", "rotating_reserves"),
    ] {
        assert_eq!(units.get(unit).unwrap().enable_abilities, vec![ability.to_owned()], "native {unit} enable_ability");
    }
    assert!(units.get("hq_infantry").unwrap().allow_in_army_hq == Some(true));

    let native_abilities = aoww_data::army_ability_data::load(&dir).unwrap();
    let static_data = Arc::make_mut(&mut w.st);
    static_data.unit_data = Arc::new(units);
    static_data.equipment = Arc::new(aoww_core::equipment::load(&dir.join("common/units/equipment")).unwrap());
    static_data.defines = Arc::new(native_defines);
    static_data.installed_dlcs.insert("Thunder at Our Gates".into());
    let catalog = Arc::make_mut(&mut static_data.border_war_traits);
    catalog.abilities.insert("extra_medics".into(), native_abilities["extra_medics"].clone());

    let hq = &mut w.training_state.templates[0][template as usize];
    hq.line_layout.clear();
    hq.set_layout_cells(&[(0, 0, "hq_infantry"), (0, 1, "hq_infantry")], &w.st.unit_data).unwrap();
    hq.set_extra_support_named("hq_field_hospital", true).unwrap();
    assert!(hq.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none());
    w.pools.manpower[0] = 1_000_000;
    w.equipment.stockpiles[0] = [1_000_000; KINDS];
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(0));

    let commander = aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(0), scope).unwrap();
    assert!(!unit_leader_has_ability(&w, commander, "extra_medics"));
    let hoisted = w.capital[0].raw();
    let id = deploy_army_hq(&mut w, CountryId(0), scope, template, hoisted).unwrap();
    let ready = w.army_command.army_hq_deployments.iter().find(|r| r.division == id).unwrap().ready_hour;
    w.event_queue.script_military_hour = Some(ready);
    w.day = ready.div_ceil(24) as u32;
    assert!(unit_leader_has_ability(&w, commander, "extra_medics"));
    activate_army_ability(&mut w, CountryId(0), scope, "extra_medics").unwrap();
    assert!(w.army_command.army_ability_activations.iter().any(|r| r.scope == scope && r.ability == "extra_medics"));
    w.event_queue.script_military_hour = None;

    let resumed = fullsave_roundtrip(&w);
    assert!(army_abilities_valid(&resumed));
    assert!(unit_leader_has_ability(&resumed, commander, "extra_medics"));
}
