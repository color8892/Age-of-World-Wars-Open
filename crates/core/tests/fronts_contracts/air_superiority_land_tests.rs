//! Land-combat consumer boundaries and native define provenance.
use aoww_core::sim::ArmyCommand;
use aoww_core::sim::BattlePlan;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivProfile;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::LineKind;
use aoww_core::sim::RAIL_LAND;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::template_combat;
#[cfg(test)]
use aoww_core::testkit::scenarios::cas_damage_reduction_for_division_at;
use aoww_core::testkit::scenarios::deploy_army_hq;
use aoww_core::testkit::scenarios::deployed_hq_index;
use aoww_core::testkit::scenarios::land_air_superiority_modifiers;
use aoww_core::testkit::scenarios::land_cas_damage_reduction;
#[cfg(test)]
use aoww_core::testkit::scenarios::land_cas_protection_snapshot;
use aoww_core::testkit::scenarios::move_one_with_belligerent;
use aoww_core::testkit::scenarios::refresh_country_mods;
use aoww_sim_land::combat::side::Side;
use aoww_sim_land::combat::side::air_superiority_defence_multiplier;
use aoww_sim_land::combat::side::apply_air_superiority;
use aoww_sim_land::combat::side::regional_air_speed_multiplier;
use aoww_tactics::land_combat::LandAirSuperiorityModifiers;
use aoww_tactics::land_combat::land_air_superiority_penalty_scale;
use std::sync::Arc;

#[test]
fn air_superiority_land_curve_uses_share_and_divisional_aa() {
    let df = aoww_core::defines::Defines::default();
    let near = |x: f32, y: f32| assert!((x - y).abs() < 0.00001, "{x} != {y}");
    near(air_superiority_defence_multiplier(&df, 100, 0.0), 0.65);
    near(air_superiority_defence_multiplier(&df, 60, 0.0), 0.93);
    near(air_superiority_defence_multiplier(&df, 50, 100.0), 1.0);
    near(air_superiority_defence_multiplier(&df, 0, 0.0), 1.0);
    near(air_superiority_defence_multiplier(&df, 100, 625.0f32.powf(2.0 / 3.0)), 0.78125);
    near(air_superiority_defence_multiplier(&df, 100, 1.0e20), 0.9125);
}

#[test]
fn air_superiority_land_penalizes_both_sides_only_for_hostile_divisions() {
    let df = aoww_core::defines::Defines::default();
    let profile = DivProfile::fallback(DivisionKind::Infantry);
    // The shared defence multiplier is consumed as breakthrough when attacking.
    for attacking in [false, true] {
        let mut side = Side { front: vec![(0, profile, 1.25, 2.0), (1, profile, 1.0, 2.0), (2, profile, 1.0, 2.0)], ..Default::default() };
        apply_air_superiority(&mut side, &df, 100, |i| match i {
            0 => Some((0.0, 1.0)),
            1 => Some((100.0, 1.0)),
            _ => None,
        });
        assert!((side.front[0].3 - 1.3).abs() < 0.00001, "attacking={attacking}");
        assert!(side.front[1].3 > side.front[0].3 && side.front[1].3 < 2.0);
        assert_eq!(side.front[2].3, 2.0, "neutral/allied divisions retain their absorption");
        assert_eq!(side.front[0].2, 1.25, "air superiority leaves the attack multiplier alone");
        let absorption = if attacking { profile.breakthrough } else { profile.defense };
        assert!(absorption * side.front[0].3 < absorption * 2.0);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn air_superiority_land_native_defines_match_the_explicit_aa_curve() {
    let dir = aoww_core::testkit::game_dir().expect("real data required");
    let df = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(df.air_superiority_impact, -0.35 * aoww_data::defines::AIR_INFLUENCE_FACTOR);
    assert_eq!(df.air_superiority_defense, 0.75);
    assert_eq!(df.air_superiority_defense_steepness, 625.0);
    assert_eq!(df.air_superiority_speed_impact, -0.3 * aoww_data::defines::AIR_INFLUENCE_FACTOR);
    assert!((air_superiority_defence_multiplier(&df, 100, 0.0) - (1.0 - 0.35 * aoww_data::defines::AIR_INFLUENCE_FACTOR)).abs() < 0.00001);
}

#[test]
fn land_air_superiority_modifiers_use_provider_recipient_and_actual_terrain() {
    let df = aoww_core::defines::Defines::default();
    let mut modifiers = vec![LandAirSuperiorityModifiers::default(); 3];
    modifiers[0].bonus = Some(0.30);
    modifiers[1].enemy_bonus = Some(-0.20);
    // Recipient's own air support and provider's own enemy reduction are irrelevant.
    modifiers[1].bonus = Some(4.0);
    modifiers[0].enemy_bonus = Some(-1.0);
    let scale = land_air_superiority_penalty_scale(&modifiers, 0, 1, -0.10).unwrap();
    assert!((scale - 1.30 * 0.70).abs() < 0.00001);
    let profile = DivProfile::fallback(DivisionKind::Infantry);
    let mut side = Side { front: vec![(0, profile, 1.25, 2.0), (1, profile, 1.0, 2.0)], ..Default::default() };
    apply_air_superiority(&mut side, &df, 60, |i| (i == 0).then_some((0.0, scale)));
    assert!((side.front[0].3 - 2.0 * (1.0 - 0.07 * scale)).abs() < 0.00001);
    assert_eq!((side.front[0].2, side.front[1].3), (1.25, 2.0));
    modifiers[1].enemy_bonus = Some(-1.0);
    assert_eq!(land_air_superiority_penalty_scale(&modifiers, 0, 1, -0.1), Some(0.0));
    modifiers[1].enemy_bonus = None;
    assert_eq!(land_air_superiority_penalty_scale(&modifiers, 0, 1, 0.0), None);
    modifiers[1].enemy_bonus = Some(0.0);
    modifiers[0].bonus = None;
    assert_eq!(land_air_superiority_penalty_scale(&modifiers, 0, 1, 0.0), None);
    assert_eq!(
        land_air_superiority_penalty_scale(&modifiers, 2, 1, 0.0),
        Some(1.0),
        "unknown modifier of an unrelated country does not poison a known pair"
    );
}

#[test]
fn land_air_superiority_modifiers_freeze_live_ideas_doctrines_and_dynamic_values_once() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.politics.ideas.iter_mut().for_each(Vec::clear);
    w.people.country_leaders.fill(None);
    w.research.doctrines.grand_doctrines.iter_mut().for_each(Vec::clear);
    w.research.doctrines.doctrine_progress.iter_mut().for_each(Vec::clear);
    let idea = |key: &str, value| aoww_core::ideas_data::IdeaDef { modifiers: [(key.into(), value)].into(), ..Default::default() };
    {
        let st = Arc::make_mut(&mut w.st);
        Arc::make_mut(&mut st.idea_data).ideas.insert("provider".into(), idea("army_bonus_air_superiority_factor", 0.05));
        Arc::make_mut(&mut st.idea_data).ideas.insert("recipient".into(), idea("enemy_army_bonus_air_superiority_factor", -0.2));
        Arc::make_mut(&mut st.doctrine_data).nodes.insert(
            "air_support".into(),
            aoww_core::doctrines::DoctrineNode {
                id: "air_support".into(),
                modifiers: [("army_bonus_air_superiority_factor".into(), 0.15)].into(),
                ..Default::default()
            },
        );
    }
    w.politics.ideas[0].push("provider".into());
    w.politics.ideas[1].push("recipient".into());
    w.research.doctrines.grand_doctrines[0].push("air_support".into());
    refresh_country_mods(&mut w);
    assert!((w.countries.country_mods[0].army_bonus_air_superiority_factor - 0.2).abs() < 0.00001);
    assert_eq!(w.countries.country_mods[1].enemy_army_bonus_air_superiority_factor, -0.2);
    for key in ["army_bonus_air_superiority_factor", "enemy_army_bonus_air_superiority_factor"] {
        assert!(aoww_core::modifiers::CountryMods::supports(key));
    }
    let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("air_support_live".into(), script("enable = { always = yes } army_bonus_air_superiority_factor = live_air_bonus"));
    w.countries.country_dynamic_mods[0].insert("air_support_live".into());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { live_air_bonus = 0.1 }"), 0);
    let frozen = land_air_superiority_modifiers(&w);
    assert!((frozen[0].bonus.unwrap() - 0.30).abs() < 0.00001, "raw sums do not re-add CountryMods");
    assert_eq!(frozen[1].enemy_bonus, Some(-0.2));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { live_air_bonus = 0.4 }"), 0);
    assert!((land_air_superiority_modifiers(&w)[0].bonus.unwrap() - 0.60).abs() < 0.00001);
    assert!((frozen[0].bonus.unwrap() - 0.30).abs() < 0.00001, "in-flight batch stays frozen");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_variable = live_air_bonus"), 0);
    assert!(land_air_superiority_modifiers(&w)[0].bonus.is_none());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("air_support_live".into(), script("enable = { always = no } army_bonus_air_superiority_factor = missing"));
    assert!((land_air_superiority_modifiers(&w)[0].bonus.unwrap() - 0.20).abs() < 0.00001);
}

#[test]
fn cas_unknown_protection_snapshot_reports_the_key_without_converting_it_to_zero() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.politics.ideas.iter_mut().for_each(Vec::clear);
    w.people.country_leaders.fill(None);
    w.event_queue.script_reward_failures.clear();
    let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("unknown_cas_protection".into(), script("enable = { always = yes } cas_damage_reduction = live_cas_protection"));
    w.countries.country_dynamic_mods[0].insert("unknown_cas_protection".into());
    let id = w.divisions.iter().find(|d| d.owner == 0).unwrap().id;
    let host = aoww_core::sim::land_rules();
    let hq = aoww_sim_land::army_hq::deployed_hq_index(&w, host, 72);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let snapshot = pool.install(|| aoww_sim_land::hourly_modifiers::project_cas_damage_reduction(&w, host, &hq));
    assert!(w.event_queue.script_reward_failures.is_empty());
    let projected = snapshot.settle(&mut w, host);
    assert_eq!(w.event_queue.script_reward_failures, vec![(0, "cas_damage_reduction".into())]);
    w.event_queue.script_reward_failures.clear();
    let frozen = land_cas_protection_snapshot(&mut w, 72);
    assert_eq!(projected, frozen);
    assert_eq!(frozen.iter().find(|row| row.0 == id).unwrap().1, None);
    assert!(frozen.windows(2).all(|rows| rows[0].0 < rows[1].0));
    assert_eq!(w.event_queue.script_reward_failures, vec![(0, "cas_damage_reduction".into())]);
    land_cas_protection_snapshot(&mut w, 72);
    assert_eq!(w.event_queue.script_reward_failures.len(), 1, "same source key is diagnosed once");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { live_cas_protection = 0.25 }"), 0);
    let resolved = land_cas_protection_snapshot(&mut w, 72);
    assert_eq!(resolved.iter().find(|row| row.0 == id).unwrap().1, Some(0.25));
    assert_eq!(frozen.iter().find(|row| row.0 == id).unwrap().1, None, "earlier batch retains its unknown value");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn land_air_superiority_native_terrain_reductions_are_loaded_separately_from_attack() {
    let dir = aoww_core::testkit::game_dir().expect("real data required");
    let terrain = aoww_core::terrain::load(&dir.join("common/terrain")).unwrap();
    for (name, expected) in [("plains", 0.0), ("forest", -0.10), ("hills", -0.05), ("mountain", -0.10), ("urban", -0.50), ("jungle", -0.25)]
    {
        assert_eq!(terrain.get(name).enemy_army_bonus_air_superiority_factor, expected, "{name}");
    }
    assert_eq!(terrain.get("forest").defense_bonus, 1150, "separate inverted terrain attack modifier remains intact");
    let units = aoww_core::units_data::load(&dir.join("common/units"));
    let liaison = units.get("hq_air_liaison").expect("native HQ liaison");
    assert_eq!(liaison.deployed_leader_modifiers.get("cas_damage_reduction"), Some(&0.05));
    assert_eq!(liaison.allow_in_army_hq, Some(true));
}

#[test]
fn cas_hq_liaison_protection_requires_ready_deployment_and_actual_front_membership() {
    let (mut w, scope, tid, ordinary) = aoww_core::testkit::hq::fixture();
    let liaison = aoww_core::units_data::SubUnit {
        name: "hq_air_liaison".into(),
        group: "support".into(),
        is_support: true,
        manpower: 200,
        allow_in_army_hq: Some(true),
        allow_in_non_army_hq: Some(false),
        deployed_leader_modifiers: [("cas_damage_reduction".into(), 0.05)].into(),
        ..Default::default()
    };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.insert("hq_air_liaison".into(), liaison);
    w.training_state.templates[0][tid as usize].set_extra_support_named("hq_air_liaison", true).unwrap();
    assert_eq!(w.training_state.templates[0][tid as usize].hq_manpower(&w.st.unit_data), 2200);
    w.army_command.battle_plans.push(BattlePlan {
        id: 77,
        owner: 0,
        kind: LineKind::Front,
        path: vec![w.capital[0].raw()],
        divisions: vec![ordinary],
        ..Default::default()
    });
    let d = *w.divisions.iter().find(|d| d.id == ordinary).unwrap();
    let base = cas_damage_reduction_for_division_at(&w, &d, 0).unwrap();
    let hoisted = w.capital[0].raw();
    deploy_army_hq(&mut w, CountryId(0), scope, tid, hoisted).unwrap();
    let ready = w.army_command.army_hq_deployments[0].ready_hour;
    assert_eq!(ready, 83, "native liaison manpower 200 extends the 2000-man HQ cooldown");
    assert_eq!(cas_damage_reduction_for_division_at(&w, &d, ready - 1), Some(base));
    assert!((cas_damage_reduction_for_division_at(&w, &d, ready).unwrap() - base - 0.05).abs() < 0.00001);
    w.army_command.army_hq_deployments[0].withdraw_hour = Some(ready + 72);
    assert_eq!(cas_damage_reduction_for_division_at(&w, &d, ready), Some(base), "withdrawing HQ no longer provides deployed support");
    w.army_command.army_hq_deployments[0].withdraw_hour = None;
    w.army_command.battle_plans.iter_mut().find(|p| p.id == 77).unwrap().divisions.clear();
    assert_eq!(cas_damage_reduction_for_division_at(&w, &d, ready), Some(base), "same army outside the bound root front gains no support");
}

/// The hourly batch (`land_cas_damage_reduction`, what combat reads) and the single-division reference
/// (`cas_damage_reduction_for_division_at`, what the older tests check) are two implementations of one
/// rule. Every division must get the same answer, including "unknown" staying unknown.
fn assert_cas_batch_matches_reference(w: &mut World, hour: u64, label: &str) {
    let hq = deployed_hq_index(w, hour);
    let batch = land_cas_damage_reduction(w, &hq);
    let divisions = w.divisions.clone();
    assert!(!divisions.is_empty(), "{label}: the fixture must have divisions");
    assert_eq!(batch.len(), divisions.len(), "{label}: one row per division");
    for d in &divisions {
        let got = batch.iter().find(|row| row.0 == d.id).unwrap_or_else(|| panic!("{label}: no row for division {}", d.id)).1;
        let expected = cas_damage_reduction_for_division_at(w, d, hour);
        match (got, expected) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-9, "{label}: division {} batch {a} != reference {b}", d.id),
            (None, None) => {}
            other => panic!("{label}: division {} known/unknown mismatch {other:?}", d.id),
        }
    }
}

#[test]
fn cas_batch_protection_matches_the_single_division_reference_in_every_source_combination() {
    let (mut w, scope, tid, ordinary) = aoww_core::testkit::hq::fixture();
    assert_cas_batch_matches_reference(&mut w, 0, "no sources");
    // Country-level source from a scripted dynamic modifier.
    let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("cas_batch_known".into(), script("enable = { always = yes } cas_damage_reduction = 0.15"));
    w.countries.country_dynamic_mods[0].insert("cas_batch_known".into());
    assert_cas_batch_matches_reference(&mut w, 0, "country modifier");
    // An unresolved source must stay unknown in both, never turn into zero.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("cas_batch_unknown".into(), script("enable = { always = yes } cas_damage_reduction = cas_batch_missing_variable"));
    w.countries.country_dynamic_mods[0].insert("cas_batch_unknown".into());
    assert_cas_batch_matches_reference(&mut w, 0, "unknown country source");
    w.countries.country_dynamic_mods[0].remove("cas_batch_unknown");
    // Deployed HQ support: before ready, ready, and withdrawn.
    let liaison = aoww_core::units_data::SubUnit {
        name: "hq_air_liaison".into(),
        group: "support".into(),
        is_support: true,
        manpower: 200,
        allow_in_army_hq: Some(true),
        allow_in_non_army_hq: Some(false),
        deployed_leader_modifiers: [("cas_damage_reduction".into(), 0.05)].into(),
        ..Default::default()
    };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.insert("hq_air_liaison".into(), liaison);
    w.training_state.templates[0][tid as usize].set_extra_support_named("hq_air_liaison", true).unwrap();
    w.army_command.battle_plans.push(BattlePlan {
        id: 77,
        owner: 0,
        kind: LineKind::Front,
        path: vec![w.capital[0].raw()],
        divisions: vec![ordinary],
        ..Default::default()
    });
    let hoisted = w.capital[0].raw();
    deploy_army_hq(&mut w, CountryId(0), scope, tid, hoisted).unwrap();
    let ready = w.army_command.army_hq_deployments[0].ready_hour;
    assert_cas_batch_matches_reference(&mut w, ready - 1, "HQ not ready");
    assert_cas_batch_matches_reference(&mut w, ready, "HQ ready");
    let d = *w.divisions.iter().find(|d| d.id == ordinary).unwrap();
    let with_hq = cas_damage_reduction_for_division_at(&w, &d, ready).unwrap();
    assert!(with_hq > cas_damage_reduction_for_division_at(&w, &d, ready - 1).unwrap(), "the HQ source is actually exercised");
    w.army_command.army_hq_deployments[0].withdraw_hour = Some(ready + 72);
    assert_cas_batch_matches_reference(&mut w, ready, "HQ withdrawing");
    w.army_command.army_hq_deployments[0].withdraw_hour = None;
    w.army_command.battle_plans.iter_mut().find(|p| p.id == 77).unwrap().divisions.clear();
    assert_cas_batch_matches_reference(&mut w, ready, "HQ outside the bound front");
    // Commander and marshal trait sources: the general counts in full, the marshal at the field-marshal ratio.
    let before = cas_damage_reduction_for_division_at(&w, &d, ready).unwrap();
    let chars = Arc::make_mut(&mut w.people.character_data);
    for (name, rank) in [("cas_general", "corps_commander"), ("cas_marshal", "field_marshal")] {
        let ch = chars.characters.len() as u32;
        chars.by_id.insert(name.into(), ch);
        chars.characters.push(aoww_core::characters::Character {
            id: name.into(),
            leader: Some(aoww_core::characters::Leader { rank: rank.into(), traits: vec!["cas_scoped".into()], ..Default::default() }),
            ..Default::default()
        });
        w.people.characters[0].insert(name.into());
    }
    let general = w.people.character_data.by_id["cas_general"];
    let marshal = w.people.character_data.by_id["cas_marshal"];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).traits.entry("cas_scoped".into()).or_default().modifiers =
        [("cas_damage_reduction".into(), 0.04)].into();
    let owner = CountryId(0);
    aoww_core::testkit::scenarios::apply(&mut w, &Command::Army(ArmyCommand::CreateArmy { owner, name: "CAS batch army".into() }));
    let army = w.army_command.armies.iter().find(|a| a.name == "CAS batch army").unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(ArmyCommand::AddToArmy { owner, army_id: army, divisions: vec![ordinary] }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(ArmyCommand::SetArmyGeneral { owner, army_id: army, general: Some(general) }),
    );
    assert_cas_batch_matches_reference(&mut w, ready, "general trait only");
    aoww_core::testkit::scenarios::apply(&mut w, &Command::Army(ArmyCommand::CreateArmyGroup { owner, name: "CAS batch group".into() }));
    let group = w.army_command.army_groups.iter().find(|g| g.name == "CAS batch group").unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(ArmyCommand::SetGroupMarshal { owner, group_id: group, marshal: Some(marshal) }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(ArmyCommand::AddArmiesToGroup { owner, group_id: group, armies: vec![army] }),
    );
    assert_cas_batch_matches_reference(&mut w, ready, "general and marshal traits");
    let d = *w.divisions.iter().find(|d| d.id == ordinary).unwrap();
    let gain = cas_damage_reduction_for_division_at(&w, &d, ready).unwrap() - before;
    let ratio = f64::from(w.st.defines.field_marshal_army_bonus_ratio);
    assert!((gain - 0.04 * (1.0 + ratio)).abs() < 1e-6, "traits are actually exercised: gain {gain}");
}

#[test]
fn air_superiority_movement_uses_current_region_hostility_share_and_equipped_aa() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.wars.declare(0, 1);
    let mut st = (*w.st).clone();
    st.prov_air_zone[1] = 0;
    st.prov_air_zone[2] = 1;
    st.terrain_speed[2] = 100;
    std::sync::Arc::make_mut(&mut st.map).adj_len_m.fill(200_000);
    let n = w.controller.len();
    let division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 1, DivisionKind::Infantry, 0);
    let mut units = aoww_core::units_data::UnitData::default();
    units.sub_units.insert("infantry".into(), aoww_core::units_data::SubUnit { name: "infantry".into(), ..Default::default() });
    let template = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
    let tc = template_combat(&template, &Default::default(), &units, |_| Default::default()).unwrap();
    let step = |zones: &[Option<(u16, u16)>], aa, railway, belligerent| {
        let mut d = division;
        d.next = 2;
        d.manual = true;
        d.org = FULL / 2;
        let mut profile = tc;
        profile.anti_air_attack = aa;
        move_one_with_belligerent(
            &st,
            &vec![4; n],
            &w.controller,
            &vec![1000; n],
            &vec![0; n],
            &vec![1000; n],
            &vec![0; n],
            &[],
            &vec![railway; n],
            &w.wars,
            &[100_000, 0],
            &[0, 0],
            &vec![WeatherCondition::Clear; n],
            &w.training_state.templates,
            &[],
            (0, 0),
            false,
            &mut d,
            Some(profile),
            &[],
            &[],
            0,
            1000,
            belligerent,
            zones,
        );
        assert_eq!(d.loc, 1);
        d.progress_m
    };
    let normal = step(&[], 0.0, 0, 0);
    assert_eq!(step(&[None, Some((1, 100))], 0.0, 0, 0), normal, "remote superiority is irrelevant");
    assert_eq!(step(&[Some((0, 100))], 0.0, 0, 0), normal, "friendly superiority is irrelevant");
    assert_eq!(step(&[Some((1, 50))], 0.0, 0, 0), normal);
    assert_eq!(step(&[Some((1, 100))], 0.0, 0, 0), (normal as f32 * 0.7).round() as i32);
    assert_eq!(step(&[Some((1, 60))], 0.0, 0, 0), (normal as f32 * 0.94).round() as i32);
    assert!(step(&[Some((1, 100))], 100.0, 0, 0) > step(&[Some((1, 100))], 0.0, 0, 0));
    assert_eq!(step(&[Some((1, 100))], 0.0, RAIL_LAND, 0), step(&[], 0.0, RAIL_LAND, 0));
    // Actual war participant is used for volunteers; national inventories
    // and fuel deliberately contradict the frozen regional assessment.
    assert_eq!(regional_air_speed_multiplier(&st, &[Some((0, 100))], &w.wars, 1, 1, 0.0), 0.7);
    let neutral = aoww_core::testkit::world(WarMode::None).0;
    assert_eq!(regional_air_speed_multiplier(&st, &[Some((1, 100))], &neutral.wars, 1, 0, 0.0), 1.0);
}

#[test]
fn parallel_land_air_modifiers_keep_country_order_and_live_script_values() {
    let names: Vec<_> = (0..73).map(|i| format!("A{i:02}")).collect();
    let tags: Vec<_> = names.iter().map(String::as_str).collect();
    let cols = tags.len() * 6;
    let data = aoww_core::testkit::grid_data(cols, 3, &tags, 1, 1);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(cols, 3, 0)), &data, WarMode::None, 1.0);
    let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(
        "live_bonus".into(),
        script(
            "enable = { always = yes } army_bonus_air_superiority_factor = live_air_bonus enemy_army_bonus_air_superiority_factor = -0.25",
        ),
    );
    for i in 0..tags.len() {
        w.alive[i] = i != 64;
        w.countries.country_dynamic_mods[i].insert("live_bonus".into());
        if i != 17 {
            let value = script(&format!("set_variable = {{ live_air_bonus = {i} }}"));
            aoww_core::script::effect_dispatch::run_effects(&mut w, &value, i as u16);
        }
    }
    let run = |threads| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| land_air_superiority_modifiers(&w).iter().map(|m| (m.bonus, m.enemy_bonus)).collect::<Vec<_>>())
    };
    let serial = run(1);
    assert_eq!(serial[17], (None, Some(-0.25)));
    assert_eq!(serial[64], (None, None));
    assert_eq!(serial[72], (Some(72.0), Some(-0.25)));
    assert_eq!(run(8), serial);
}
