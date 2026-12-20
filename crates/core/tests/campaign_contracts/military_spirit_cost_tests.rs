use aoww_core::modifiers::FixedModifiers;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::power_balance::PowerBalance;
use aoww_core::testkit::scenarios::military_spirit_cost_factor;
use aoww_core::testkit::steps::construct_advisor_trait_roles;
const ARMY: &str = "army_spirit_category_type_cost_factor";
const NAVY: &str = "navy_spirit_category_type_cost_factor";
const AIR: &str = "air_spirit_category_type_cost_factor";
use aoww_core::sim::Agency;
use aoww_core::sim::DoctrineProgress;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::testkit::script;
use std::collections::HashMap;
use std::sync::Arc;
fn raw(text: &str) -> FixedModifiers {
    FixedModifiers::native_from_block(&aoww_core::pdx::parse(text).0, &HashMap::new())
}
fn world() -> World {
    let data = aoww_core::testkit::grid_data(12, 3, &["AAA", "BBB", "CCC"], 0, 0);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0)
}
fn idea(w: &mut World, id: &str, text: &str) {
    let block = aoww_core::pdx::parse(text).0;
    let modifiers = block.items.iter().filter_map(|i| Some((i.key?.to_owned(), i.value.as_f64()? as f32))).collect();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data)
        .ideas
        .insert(id.into(), aoww_core::ideas_data::IdeaDef { modifiers, ideology_acceptance: raw(text), ..Default::default() });
}
fn dynamic(w: &mut World, text: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert("live".into(), script(text));
}
#[test]
fn military_spirit_cost_zero_negative_unrelated_unknown_and_nonfinite_are_distinct() {
    let mut w = world();
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
    idea(&mut w, "absent", "unrelated = unknown");
    w.politics.ideas[0].push("absent".into());
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
    idea(
        &mut w,
        "cost",
        "army_spirit_category_type_cost_factor = -0.1 navy_spirit_category_type_cost_factor = 0 air_spirit_category_type_cost_factor = -1.25",
    );
    w.politics.ideas[0].push("cost".into());
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-0.1f32 as f64));
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), NAVY), Ok(0.0));
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), AIR), Ok(-1.25));
    aoww_core::testkit::assert_world_unchanged!(w, assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-0.1f32 as f64)));
    idea(&mut w, "cost", "army_spirit_category_type_cost_factor = unknown");
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err());
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), NAVY), Ok(0.0));
    idea(&mut w, "cost", "army_spirit_category_type_cost_factor = 0");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.get_mut("cost").unwrap().modifiers.insert(ARMY.into(), f32::NAN);
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err());
    w.politics.ideas[0].pop();
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
    assert!(military_spirit_cost_factor(&w, CountryId(NONE), ARMY).is_err());
    assert!(military_spirit_cost_factor(&w, CountryId(0), "unknown_category").is_err());
}
#[test]
fn military_spirit_cost_dynamic_original_enable_variable_constant_and_removal() {
    let mut w = world();
    w.countries.country_dynamic_mods[0].insert("live".into());
    dynamic(&mut w, "enable = { unknown_gate = yes } unrelated = missing");
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
    dynamic(&mut w, "enable = { always = no } army_spirit_category_type_cost_factor = missing");
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
    dynamic(&mut w, "enable = { unknown_gate = yes } army_spirit_category_type_cost_factor = 0");
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err());
    dynamic(&mut w, "enable = bad army_spirit_category_type_cost_factor = 0");
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err());
    dynamic(&mut w, "enable = { always = yes } army_spirit_category_type_cost_factor = missing");
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err());
    w.script_vars.country_vars[0].set_proven("missing".into(), -10_000);
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-0.1f32 as f64));
    w.script_vars.country_vars[0].insert("missing".into(), -0.1);
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err(), "unproven floating variable is not Known");
    dynamic(&mut w, "army_spirit_category_type_cost_factor = @discount");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifier_constants
        .insert("live".into(), [("@discount".into(), "-0.25".into())].into());
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-0.25));
    dynamic(&mut w, "army_spirit_category_type_cost_factor = 0.1");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.get_mut("live").unwrap().items[0].value =
        aoww_core::pdx::ScriptValue::Scalar("0.1".into());
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err());
    dynamic(&mut w, "army_spirit_category_type_cost_factor = 0");
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
    w.countries.country_dynamic_mods[0].clear();
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
}
#[test]
fn military_spirit_cost_tech_doctrine_rewards_agency_leader_attache_bop_and_timed_sources() {
    let mut w = world();
    let idx = w.st.tech.techs.len();
    let tech = Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech);
    tech.techs.push(aoww_core::tech::Technology {
        id: "cost_tech".into(),
        ideology_acceptance: raw("army_spirit_category_type_cost_factor = -0.125"),
        ..Default::default()
    });
    tech.id_to_index.insert("cost_tech".into(), idx as u16);
    for r in &mut w.research.researched {
        r.push(false);
    }
    w.research.researched[0][idx] = true;
    assert!(!w.st.intel_data.visibility.technology_modifiers.contains_key("cost_tech"));
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-0.125), "raw tech retention is independent of intel whitelist");
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).doctrine_data);
    d.nodes.insert(
        "grand".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "grand".into(),
            ideology_acceptance: vec![raw("army_spirit_category_type_cost_factor = -0.125")],
            ..Default::default()
        },
    );
    d.nodes.insert(
        "sub".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "sub".into(),
            ideology_acceptance: vec![raw("army_spirit_category_type_cost_factor = -0.125")],
            rewards: vec![aoww_core::doctrines::DoctrineReward {
                ideology_acceptance: vec![raw("army_spirit_category_type_cost_factor = -0.125")],
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    w.research.doctrines.grand_doctrines[0].push("grand".into());
    w.research.doctrines.doctrine_progress[0].push(DoctrineProgress {
        grand: "grand".into(),
        sub: "sub".into(),
        unlocked: 1,
        ..Default::default()
    });
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-0.5));
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.upgrades.push(aoww_core::intelligence::UpgradeDef {
        id: "cost".into(),
        level_modifiers: vec![[(ARMY.into(), -0.125)].into()],
        level_native_modifiers: vec![raw("army_spirit_category_type_cost_factor = -0.125")],
        ..Default::default()
    });
    intel.static_native_modifiers.insert("attache_sent".into(), raw("army_spirit_category_type_cost_factor = -0.125"));
    intel.attache_sent_modifiers.push((ARMY.into(), -0.125));
    w.people.agency[0] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
    w.people.attaches.push((0, 1));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).leader_acceptance)
        .insert("cost_leader".into(), raw("army_spirit_category_type_cost_factor = -0.125"));
    w.people.country_leaders[0] = Some(aoww_core::game_data::LeaderInfo { traits: vec!["cost_leader".into()], ..Default::default() });
    let bop = Arc::make_mut(&mut Arc::make_mut(&mut w.st).bop);
    bop.defs.push(aoww_core::bop::BopDef {
        id: "cost_bop".into(),
        ranges: vec![aoww_core::bop::BopRange {
            id: "center".into(),
            native_modifiers: raw("army_spirit_category_type_cost_factor = -0.125"),
            ..Default::default()
        }],
        ..Default::default()
    });
    w.countries.power_balance_state[0] = Some(PowerBalance { def: 0, range: Some(0), ..Default::default() });
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-1.0));
    let decision = w.st.decision_data.decisions.len() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).decisions.push(aoww_core::decisions::Decision {
        id: "cost_decision".into(),
        modifier: Some(script("army_spirit_category_type_cost_factor = -0.125")),
        ideology_acceptance: Some(raw("army_spirit_category_type_cost_factor = -0.125")),
        ..Default::default()
    });
    w.statecraft.decisions.decisions_active[0].push((decision, w.day + 1));
    Arc::make_mut(&mut w.st).targeted_decisions = Arc::new(aoww_core::targeted_decision_data::TargetedDecisionData::from_str(
        "cost.txt",
        "cat = { timed = { targets = { BBB } days_remove = 2 modifier = { army_spirit_category_type_cost_factor = -0.125 } } }",
    ));
    aoww_core::testkit::seed_targeted_runtime(
        &mut w,
        0,
        "cat",
        "timed",
        aoww_core::targeted_decision_candidates::TargetId::Country(1),
        1,
        2,
    );
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-1.25));
    w.day += 1;
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-1.125));
    w.research.researched[0][idx] = false;
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-1.0));
}
#[cfg(feature = "real-data-tests")]
#[test]
fn military_spirit_cost_native_finland_static_and_symbolic_dynamic_sources() {
    let (native, _) = aoww_core::testkit::real_world(WarMode::None).expect("native data required, no skip");
    let mut w = world();
    for (id, key) in [("FIN_finnish_army_fake", ARMY), ("FIN_finnish_navy_fake", NAVY), ("FIN_finnish_airforce_fake", AIR)] {
        let def = native.st.idea_data.ideas.get(id).expect("actual Finland native static definition").clone();
        assert_eq!(def.modifiers.get(key), Some(&-0.1f32));
        assert_eq!(def.ideology_acceptance.get(key), Some(Some(-10_000)));
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(id.into(), def);
        w.politics.ideas[0] = vec![id.into()];
        assert_eq!(military_spirit_cost_factor(&w, CountryId(0), key), Ok(-0.1f32 as f64));
    }
    w.politics.ideas[0].clear();
    let id = "FIN_finnish_army";
    let block = native.st.intel_data.visibility.dynamic_modifiers.get(id).expect("native Finland dynamic producer").clone();
    let token = block
        .items
        .iter()
        .find(|i| i.key.as_deref() == Some(ARMY))
        .unwrap()
        .value
        .original_scalar()
        .expect("actual symbolic token")
        .to_owned();
    assert_eq!(token, "FIN_finnish_army_army_spirit_category_type_cost_factor");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(id.into(), block);
    w.countries.country_dynamic_mods[0].insert(id.into());
    assert!(military_spirit_cost_factor(&w, CountryId(0), ARMY).is_err());
    w.script_vars.country_vars[0].set_proven(token, -10_000);
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(-0.1f32 as f64));
    w.countries.country_dynamic_mods[0].clear();
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.0));
}

#[test]
fn military_spirit_cost_advisor_base_delta_and_country_trait_are_counted_once() {
    let mut w = world();
    let character = aoww_core::characters::Character {
        id: "person".into(),
        advisors: vec![aoww_core::characters::Advisor {
            slot: "political_advisor".into(),
            token: "advisor".into(),
            traits: vec!["base".into()],
            ..Default::default()
        }],
        ..Default::default()
    };
    let characters = aoww_core::characters::CharacterData {
        characters: vec![character],
        by_id: HashMap::from([("person".into(), 0)]),
        by_token: HashMap::from([("advisor".into(), (0, 0))]),
        ..Default::default()
    };
    let traits = aoww_core::characters::TraitData {
        traits: HashMap::from([("base".into(), vec![(ARMY.into(), 0.125)])]),
        ideology_acceptance: HashMap::from([("base".into(), raw("army_spirit_category_type_cost_factor = 0.125"))]),
        ..Default::default()
    };
    aoww_core::characters::register_ideas(&characters, &traits, Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data));
    w.people.character_data = Arc::new(characters);
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.leader_traits).extend([
        ("base".into(), vec![(ARMY.into(), 0.125)]),
        ("extra".into(), vec![(ARMY.into(), 0.25)]),
        ("leader".into(), vec![(ARMY.into(), -0.125)]),
    ]);
    Arc::make_mut(&mut st.leader_acceptance).extend([
        ("base".into(), raw("army_spirit_category_type_cost_factor = 0.125")),
        ("extra".into(), raw("army_spirit_category_type_cost_factor = 0.25")),
        ("leader".into(), raw("army_spirit_category_type_cost_factor = -0.125")),
    ]);
    w.politics.ideas[0].push("advisor".into());
    w.people.characters[0].insert("person".into());
    construct_advisor_trait_roles(&mut w, 0);
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.125));
    assert!(aoww_core::testkit::steps::change_character_trait(&mut w, 0, "extra", true, Some("political_advisor"), None));
    assert!(aoww_core::testkit::steps::change_character_trait(&mut w, 0, "base", false, Some("political_advisor"), None));
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.25));
    w.people.country_leaders[0] = Some(aoww_core::game_data::LeaderInfo { traits: vec!["leader".into()], ..Default::default() });
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.125));
    assert_eq!(military_spirit_cost_factor(&w, CountryId(0), ARMY), Ok(0.125));
}
