use crate::sim::WarMode;
use crate::sim::targeted_decisions::launch_targeted;
use aoww_core::sim::MissionCompletionError;
use aoww_core::testkit::scenarios::political_power_daily;
use aoww_core::testkit::steps::active_targeted_combat_modifiers;
use std::sync::Arc;

#[test]
fn decision_active_modifiers_expire_and_saved_timers_restore_pair_bonuses() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let tag = w.st.tag_lookup.iter().find(|(_, c)| **c == 1).unwrap().0.clone();
    let parse = |s: &str| crate::pdx::Script::from_block(&crate::pdx::parse(s).0, &Default::default());
    let category = w.st.decision_data.categories.len() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).categories.push(crate::decisions::Category {
        id: "timed_modifier_category".into(),
        allowed: Some(parse("always = no")),
        ..Default::default()
    });
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).decisions.push(crate::decisions::Decision {
        id: "timed_modifiers".into(),
        category,
        modifier: Some(parse("industrial_capacity_factory = 0.25 political_power_cost = 0.3")),
        targeted_modifiers: vec![
            crate::ideas_data::TargetedModifierSource {
                source_id: "timed_modifiers".into(),
                source_file: "fixture".into(),
                ordinal: 0,
                block: parse(&format!("tag = {tag} attack_bonus_against = @attack defense_bonus_against = -0.1")),
                constants: [("@attack".to_owned(), "0.2".to_owned())].into(),
            },
            crate::ideas_data::TargetedModifierSource {
                source_id: "timed_modifiers".into(),
                source_file: "fixture".into(),
                ordinal: 1,
                block: parse(&format!("tag = {tag} attack_bonus_against = 0.7 breakthrough_bonus_against = 0.8")),
                constants: Default::default(),
            },
        ],
        ..Default::default()
    });
    let d = (w.st.decision_data.decisions.len() - 1) as u16;
    w.statecraft.decisions.decisions_active[0].push((d, w.day + 2));
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, 0);
    assert_eq!(w.countries.country_mods[0].factory_output, 0.25);
    assert_eq!(w.countries.country_mods[0].political_power_cost, 0.3);
    assert!((political_power_daily(&w, 0) - 1.7).abs() < 0.0001);
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 1), (0.2, -0.1, 0.0));
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 0), (0.0, 0.0, 0.0));
    Arc::make_mut(&mut w.st).targeted_decisions = Arc::new(crate::targeted_decision_data::TargetedDecisionData::from_str(
        "fixture/timed_from.txt",
        &format!(
            "from_category = {{ from_modifier = {{ targets = {{ {tag} }} days_remove = 2 targeted_modifier = {{ tag = FROM defense_bonus_against = 0.1 }} targeted_modifier = {{ tag = FROM attack_bonus_against = 0.7 }} }} }}"
        ),
    ));
    crate::testkit::seed_targeted_runtime(
        &mut w,
        0,
        "from_category",
        "from_modifier",
        crate::targeted_decision_candidates::TargetId::Country(1),
        0,
        0,
    );
    launch_targeted(&mut w, 0, "from_category", "from_modifier", crate::targeted_decision_candidates::TargetId::Country(1)).unwrap();
    assert_eq!(
        active_targeted_combat_modifiers(&w, 0, 1),
        (0.2, 0.0, 0.0),
        "the first matching row wins even when it omits attack_bonus_against"
    );
    assert_eq!(active_targeted_combat_modifiers(&w, 0, 0), (0.0, 0.0, 0.0));
    let file = crate::testkit::TempSave::new("decision-mods");
    crate::sim::save_state::save_to(&w, &file).unwrap();
    let mut loaded = w.clone();
    loaded.statecraft.decisions.decisions_active[0].clear();
    loaded.statecraft.targeted.runtime[0].clear();
    crate::sim::save_state::load_from(&mut loaded, &file).unwrap();
    assert_eq!(active_targeted_combat_modifiers(&loaded, 0, 1), (0.2, 0.0, 0.0));
    crate::sim::world_day::step_day(&mut loaded);
    assert_eq!(loaded.countries.country_mods[0].factory_output, 0.25);
    assert_eq!(active_targeted_combat_modifiers(&loaded, 0, 1), (0.2, 0.0, 0.0));
    crate::sim::world_day::step_day(&mut loaded);
    assert_eq!(loaded.countries.country_mods[0].factory_output, 0.0);
    assert_eq!(loaded.countries.country_mods[0].political_power_cost, 0.0);
    assert_eq!(political_power_daily(&loaded, 0), 2.0);
    assert_eq!(active_targeted_combat_modifiers(&loaded, 0, 1), (0.0, 0.0, 0.0));
}

#[test]
fn decision_lifecycle_error_display() {
    assert_eq!(MissionCompletionError::InvalidCountry.to_string(), "country does not exist or is not alive");
    assert_eq!(MissionCompletionError::InvalidMission.to_string(), "mission does not exist");
    assert_eq!(MissionCompletionError::NotActive.to_string(), "mission is not active");
    assert_eq!(MissionCompletionError::NotSelectable.to_string(), "mission is not selectable");
    assert_eq!(MissionCompletionError::Cancelled.to_string(), "mission cancellation trigger is active");
    assert_eq!(MissionCompletionError::Expired.to_string(), "mission has expired");
    assert_eq!(MissionCompletionError::Unavailable.to_string(), "mission available conditions are not met");
    assert_eq!(MissionCompletionError::Unknown.to_string(), "mission available conditions could not be evaluated");
}
