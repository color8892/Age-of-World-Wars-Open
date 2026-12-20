//! End-to-end coverage for declaration cause capture and the v176 World tail.
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
#[cfg(test)]
use aoww_core::testkit::steps::country_ai;
use aoww_core::testkit::steps::expire_wargoals;
use aoww_core::testkit::steps::grant_wargoal;
use std::sync::Arc;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let mut world = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut world.st).wargoal_types = Arc::new(vec![
        aoww_core::game_data::WargoalType { id: "take_state".into(), expire_days: Some(2) },
        aoww_core::game_data::WargoalType { id: "take_state_focus".into(), expire_days: Some(20) },
    ]);
    world.alive.fill(true);
    world.focus.manual.fill(true);
    world.production.build_manual.fill(true);
    world.production.production_manual.fill(true);
    world.training_state.recruit_manual.fill(true);
    world.session.human_country = Some(0);
    world
}

use aoww_core::testkit::diplomacy::declare_war_with_type;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war_using_wargoal;
use aoww_core::testkit::steps::player_declare;

#[test]
fn player_declaration_records_only_a_unique_typed_goal_and_survives_expiry() {
    let mut world = fixture();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut world, CountryId(0), 1, Some("take_state"), 1).unwrap();
    assert_ne!(aoww_core::country_ai::diplomacy_war::diplo_status(&world, CountryId(0), 1) & aoww_core::sim::diplo::CAN_DECLARE, 0);

    player_declare(&mut world, CountryId(0), 1);
    assert!(world.wars.at_war(0, 1));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, Some("take_state")), Some(true));
    assert!(!world.statecraft.war_goals.wargoals[0].contains(&1), "the goal is consumed by the successful declaration");

    world.day = 2;
    expire_wargoals(&mut world);
    assert_eq!(
        aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, Some("take_state")),
        Some(true),
        "goal expiry after the declaration cannot rewrite the frozen cause"
    );
    assert_eq!(
        aoww_core::script::conditions::trigger(&world, &script("has_war_with_wargoal_against = { target = BBB type = take_state }"), 0),
        Some(true)
    );
}

#[test]
fn player_declaration_marks_ambiguous_multiple_rights_unknown() {
    let mut world = fixture();
    grant_wargoal(&mut world, CountryId(0), 1, Some("take_state")).unwrap();
    grant_wargoal(&mut world, CountryId(0), 1, Some("take_state_focus")).unwrap();
    player_declare(&mut world, CountryId(0), 1);

    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, None), Some(true));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, Some("take_state")), None);
    assert_eq!(
        aoww_core::script::conditions::trigger(&world, &script("has_war_with_wargoal_against = { target = BBB type = take_state }"), 0),
        None
    );

    let mut mixed = fixture();
    grant_wargoal(&mut mixed, CountryId(0), 1, Some("take_state")).unwrap();
    grant_wargoal(&mut mixed, CountryId(0), 1, None).unwrap();
    player_declare(&mut mixed, CountryId(0), 1);
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&mixed, CountryId(0), 1, None), Some(true));
    assert_eq!(
        aoww_core::testkit::steps::has_war_with_wargoal_origin(&mixed, CountryId(0), 1, Some("take_state")),
        None,
        "a typed and an untyped right do not prove which cause was selected"
    );
}

#[test]
fn typed_script_declaration_uses_explicit_type_but_generic_script_war_stays_unknown() {
    let mut typed = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut typed, &script("declare_war_on = { target = BBB type = take_state }"), 0);
    assert!(typed.wars.at_war(0, 1));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&typed, CountryId(0), 1, Some("take_state")), Some(true));

    let mut generic = fixture();
    grant_wargoal(&mut generic, CountryId(0), 1, Some("take_state")).unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut generic, &script("declare_war_on = { target = BBB }"), 0);
    assert!(generic.wars.at_war(0, 1));
    assert_eq!(
        aoww_core::testkit::steps::has_war_with_wargoal_origin(&generic, CountryId(0), 1, None),
        None,
        "a generic script declaration must not infer provenance from unrelated held goals"
    );
    assert!(
        aoww_core::sim::wargoals::has_usable_wargoal(&generic, CountryId(0), 1),
        "generic script declaration does not consume the grant"
    );
}

#[test]
fn declaration_callback_sees_origin_before_on_action_and_duplicate_retry_is_idempotent() {
    let mut world = fixture();
    {
        let st = Arc::make_mut(&mut world.st);
        let mut actions = Arc::make_mut(&mut st.on_actions).actions.clone();
        let mut action = aoww_core::on_actions::OnActionDef::default();
        action.effects.push(script(
            "if = { limit = { has_war_with_wargoal_against = { target = BBB type = take_state } } set_country_flag = origin_seen create_wargoal = { target = BBB type = take_state_focus } declare_war_on = { target = CCC } }",
        ));
        actions.insert("on_war_relation_added".into(), action);
        Arc::make_mut(&mut st.on_actions).actions = actions;
    }
    grant_wargoal(&mut world, CountryId(0), 1, Some("take_state")).unwrap();
    player_declare(&mut world, CountryId(0), 1);

    assert_eq!(
        aoww_core::script::conditions::trigger(&world, &script("has_country_flag = origin_seen"), 0),
        Some(true),
        "on_war_relation_added runs after the cause is published"
    );
    assert_eq!(world.war.war_goal_origins.len(), 1);
    assert!(world.wars.at_war(0, 2), "callback actually starts the nested war");
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 2, None), None);
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&world, CountryId(0), 1), "callback grant survives outer declaration");
    grant_wargoal(&mut world, CountryId(0), 1, Some("take_state_focus")).unwrap();
    declare_war_using_wargoal(&mut world, CountryId(0), CountryId(1));
    assert_eq!(world.war.war_goal_origins.len(), 1, "retry against an existing relation cannot add or replace cause");
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, Some("take_state")), Some(true));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&world, CountryId(0), 1));
}

#[test]
fn rejected_declaration_keeps_goal_and_does_not_create_origin() {
    let mut world = fixture();
    grant_wargoal(&mut world, CountryId(0), 1, Some("take_state")).unwrap();
    world.alive[1] = false;
    declare_war_using_wargoal(&mut world, CountryId(0), CountryId(1));

    assert!(!world.wars.at_war(0, 1));
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&world, CountryId(0), 1));
    assert!(world.war.war_goal_origins.is_empty());
}

#[test]
fn ai_daily_entry_records_goal_cause_and_does_not_inherit_it_to_an_ally() {
    let mut world = fixture();
    world.focus.manual[0] = false;
    world.diplomacy.factions.leader[0] = Some(0);
    world.diplomacy.factions.leader[2] = Some(0);
    grant_wargoal(&mut world, CountryId(0), 1, Some("take_state")).unwrap();
    country_ai(&mut world);
    assert!(world.wars.at_war(0, 1));
    assert!(world.wars.at_war(2, 1));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, Some("take_state")), Some(true));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(2), 1, None), None);
    assert_eq!(world.war.war_goal_origins.len(), 1);
}

#[test]
fn war_origin_trigger_preserves_country_scopes_and_rejects_malformed_type_queries() {
    let mut world = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut world, &script("declare_war_on = { target = BBB type = take_state }"), 0);
    assert_eq!(
        aoww_core::script::trigger_with_operation_countries(
            &world,
            &script("has_war_with_wargoal_against = { target = FROM type = take_state }"),
            0,
            1
        ),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&world, &script("AAA = { has_war_with_wargoal_against = BBB }"), 2), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&world, &script("has_war_with_wargoal_against = AAA"), 1), Some(false));
    // A historical/raw relation without the newly observed defender context
    // still cannot infer a reverse declaration from the attacker's cause.
    world.wars.forget_isolated_defenders();
    assert_eq!(aoww_core::script::conditions::trigger(&world, &script("has_war_with_wargoal_against = AAA"), 1), None);
    for bad in [
        "target = BBB type = take_state type = take_state_focus",
        "target = BBB target = CCC",
        "target = BBB type = {}",
        "target = BBB days = 1",
    ] {
        assert_eq!(
            aoww_core::script::conditions::trigger(&world, &script(&format!("has_war_with_wargoal_against = {{ {bad} }}")), 0),
            None
        );
    }
}

#[test]
fn white_peace_prunes_only_ended_pair_and_same_pair_can_get_a_new_origin() {
    let mut world = fixture();
    declare_war_with_type(&mut world, CountryId(0), CountryId(1), Some("take_state"));
    declare_war_with_type(&mut world, CountryId(0), CountryId(2), Some("take_state_focus"));
    aoww_core::testkit::diplomacy::make_white_peace(&mut world, 0, 1).unwrap();

    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, Some("take_state")), Some(false));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 2, Some("take_state_focus")), Some(true));
    world.day += 181;
    declare_war_with_type(&mut world, CountryId(0), CountryId(1), Some("take_state_focus"));
    assert_eq!(aoww_core::testkit::steps::has_war_with_wargoal_origin(&world, CountryId(0), 1, Some("take_state_focus")), Some(true));
    assert_eq!(world.war.war_goal_origins.len(), 2);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_wargoal_type_is_queryable_through_script_after_a_direct_declaration() {
    let Some((mut world, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("POL").expect("native POL");
    let target = data.tag("GER").expect("native GER");
    let directory = aoww_core::testkit::game_dir().expect("required native game directory");
    let text = aoww_core::pdx::read_text(&directory.join("events/AAT_Denmark.txt")).unwrap();
    fn find_declaration(s: &aoww_core::pdx::Script) -> Option<aoww_core::pdx::ScriptItem> {
        for item in &s.items {
            if item.key.as_deref() == Some("declare_war_on")
                && item.value.as_block().is_some_and(|b| b.get_str("type") == Some("independence_wargoal"))
            {
                return Some(item.clone());
            }
            if let Some(found) = item.value.as_block().and_then(find_declaration) {
                return Some(found);
            }
        }
        None
    }
    let declaration = find_declaration(&script(&text)).expect("native Denmark independence declaration");
    assert_eq!(declaration.value.as_block().unwrap().get_str("target"), Some("ROOT"));
    let kind = declaration.value.as_block().unwrap().get_str("type").unwrap().to_owned();
    assert!(world.st.wargoal_types.iter().any(|row| row.id == kind));
    let native_from_scope = aoww_core::pdx::Script {
        items: vec![aoww_core::pdx::ScriptItem {
            key: Some("FROM".into()),
            op: aoww_core::pdx::Op::Eq,
            value: aoww_core::pdx::ScriptValue::Block(aoww_core::pdx::Script { items: vec![declaration] }),
        }],
    };
    let mut action = aoww_core::on_actions::OnActionDef::default();
    action.effects.push(native_from_scope);
    Arc::make_mut(&mut Arc::make_mut(&mut world.st).on_actions).actions.clear();
    Arc::make_mut(&mut Arc::make_mut(&mut world.st).on_actions).actions.insert("native_origin_probe".into(), action);
    // Exercise the original native type/ROOT payload, with controlled event
    // actors. This proves script dispatch, not the whole Denmark event chain.
    aoww_core::sim::world_decisions::fire_on_action(&mut world, "native_origin_probe", target, owner);
    assert!(world.wars.at_war(owner, target), "fixture pair should accept a direct declaration");
    let query = script(&format!("has_war_with_wargoal_against = {{ target = GER type = {kind} }}"));
    assert_eq!(
        aoww_core::script::conditions::trigger(&world, &query, owner),
        Some(true),
        "native goal id is preserved as the trigger payload"
    );
}
