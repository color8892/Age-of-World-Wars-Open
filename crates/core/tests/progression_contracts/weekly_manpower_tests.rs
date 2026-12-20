use aoww_core::sim::World;
use aoww_core::sim::{Command, CountryId, WarMode, decision_state};
use aoww_core::testkit::script;
use aoww_core::testkit::steps::live_weekly_manpower;
use aoww_core::testkit::steps::tick_weekly_manpower;
use std::sync::Arc;
fn scalar_source(w: &mut World, c: u16, value: f32) {
    let id = format!("weekly_scalar_fixture_{c}");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        id.clone(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([("weekly_manpower".into(), value)]),
            ..Default::default()
        },
    );
    if !w.politics.ideas[c as usize].iter().any(|x| x == &id) {
        w.politics.ideas[c as usize].push(id);
    }
    aoww_core::testkit::steps::refresh_country_mods_of(w, c);
}
fn total(w: &World, c: usize) -> i128 {
    i128::from(w.pools.manpower[c]) * 1_000_000 + i128::from(w.countries.trickle_carry[c])
}
fn decision(w: &mut World, rate: &str, days: u32) -> u16 {
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data);
    let category = data.categories.len() as u16;
    data.categories.push(aoww_core::decisions::Category { id: "weekly_fixture".into(), ..Default::default() });
    let id = data.decisions.len() as u16;
    data.decisions.push(aoww_core::decisions::Decision {
        id: "weekly_people".into(),
        category,
        cost: 1,
        days_remove: days,
        modifier: Some(script(&format!("weekly_manpower = {rate}"))),
        ..Default::default()
    });
    id
}
fn full(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("weekly-manpower");
    aoww_core::sim::save_state::save_to(w, &path).expect("current complete Header writer");
    aoww_core::save::read(&path).unwrap()
}
#[test]
fn weekly_manpower_signed_calendar_micro_and_shared_hospital_reserve() {
    let (base, _) = aoww_core::testkit::world(WarMode::None);
    assert!(aoww_core::modifiers::CountryMods::supports("weekly_manpower"));
    let mut mods = aoww_core::modifiers::CountryMods::default();
    mods.add("weekly_manpower", 14.0);
    mods.add("weekly_manpower", -7.0);
    assert_eq!(mods.weekly_manpower, 7.0);
    for weekly in [25.0, -25.0, 0.000001, -0.000001, 1.234567, -1.234567] {
        let mut w = base.clone();
        w.pools.manpower[0] = 1000;
        w.countries.trickle_carry[0] = 0;
        scalar_source(&mut w, 0, weekly);
        let before = total(&w, 0);
        // Pure quota-unit test: independently inspect each calendar phase; no scheduler/timer claim.
        for phase in 0..7 {
            w.day = phase;
            tick_weekly_manpower(&mut w).unwrap();
            assert!((0..1_000_000).contains(&w.countries.trickle_carry[0]));
        }
        assert_eq!(total(&w, 0) - before, (f64::from(weekly) * 1_000_000.0).round() as i128);
    }
    let mut w = base;
    w.pools.manpower[0] = 10;
    w.countries.trickle_carry[0] = 0;
    let hospital = aoww_core::units_data::SupportStats { casualty_trickleback: 0.5, ..Default::default() };
    let returned = aoww_sim_land::support_companies::settle_casualties(&mut w.divisions[0], 1, &hospital, 0.0, 1000, 0.0);
    assert_eq!(returned, 500_000);
    w.countries.trickle_carry[0] += returned;
    scalar_source(&mut w, 0, 7.0);
    tick_weekly_manpower(&mut w).unwrap();
    assert_eq!((w.pools.manpower[0], w.countries.trickle_carry[0]), (11, 500_000));
    scalar_source(&mut w, 0, -7.0);
    tick_weekly_manpower(&mut w).unwrap();
    assert_eq!((w.pools.manpower[0], w.countries.trickle_carry[0]), (10, 500_000));
    w.pools.manpower[0] = 0;
    w.countries.trickle_carry[0] = 0;
    tick_weekly_manpower(&mut w).unwrap();
    assert_eq!(total(&w, 0), 0);
    scalar_source(&mut w, 0, 7.0);
    tick_weekly_manpower(&mut w).unwrap();
    assert_eq!(total(&w, 0), 1_000_000, "no negative debt survives an empty reserve");
}
#[test]
fn weekly_manpower_zero_and_invalid_inputs_are_atomic() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let before = aoww_core::testkit::world_bytes(&w);
    tick_weekly_manpower(&mut w).unwrap();
    assert!(before == aoww_core::testkit::world_bytes(&w));
    scalar_source(&mut w, 0, 7.0);
    assert!(w.alive[1]);
    scalar_source(&mut w, 1, f32::NAN);
    let before = (w.pools.manpower.clone(), w.countries.trickle_carry.clone());
    assert!(tick_weekly_manpower(&mut w).is_err());
    assert_eq!((w.pools.manpower.clone(), w.countries.trickle_carry.clone()), before);
    scalar_source(&mut w, 1, f32::MAX);
    assert!(tick_weekly_manpower(&mut w).is_err());
    assert_eq!((w.pools.manpower.clone(), w.countries.trickle_carry.clone()), before);
}
#[test]
fn weekly_manpower_real_decision_command_daily_route_expiry_and_full_header_one_eight() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.session.human_country = Some(0);
    w.training_state.recruit_manual[0] = true;
    w.focus.manual[0] = true;
    w.politics.political_power[0] = 100_000;
    let d = decision(&mut w, "21", 2);
    let control = w.clone();
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(0), d).map(|s| s.0), Some(decision_state::READY));
    let pp = w.politics.political_power[0];
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::TakeDecision { owner: CountryId(0), decision: d }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::TakeDecision { owner: CountryId(0), decision: d })],
    );
    assert!(w.politics.political_power[0] < pp);
    assert!(w.statecraft.decisions.decisions_active[0].iter().any(|&(id, end)| id == d && end == 2));
    assert_eq!(w.countries.country_mods[0].weekly_manpower, 21.0);
    let bytes = full(&w);
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes.clone()).unwrap();
    assert!(bytes == full(&loaded));
    let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let p8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut control = control;
    for expected in [3_000_000i128, 6_000_000, 6_000_000] {
        p1.install(|| aoww_core::sim::world_day::step_day(&mut w));
        p8.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
        p1.install(|| aoww_core::sim::world_day::step_day(&mut control));
        assert_eq!(total(&w, 0) - total(&control, 0), expected, "actual day-entry consumer must accrue only while active");
        let left = full(&w);
        let right = full(&loaded);
        assert!(left == right, "full Header1/8 continuation differs: left={} right={}", left.len(), right.len());
    }
    assert_eq!(w.countries.country_mods[0].weekly_manpower, 0.0);
    assert!(!w.statecraft.decisions.decisions_active[0].iter().any(|&(id, end)| id == d && end > w.day));
}
#[test]
fn weekly_manpower_decision_variable_negative_source_is_live_and_paid() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.politics.political_power[0] = 100_000;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { weekly_people = -25 }"), 0);
    let d = decision(&mut w, "weekly_people", 7);
    let before = total(&w, 0);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::TakeDecision { owner: CountryId(0), decision: d }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::TakeDecision { owner: CountryId(0), decision: d })],
    );
    assert_eq!(w.countries.country_mods[0].weekly_manpower, -25.0);
    tick_weekly_manpower(&mut w).unwrap();
    assert_eq!(total(&w, 0) - before, -3_571_429);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { weekly_people = 14 }"), 0);
    assert_eq!(
        w.countries.country_mods[0].weekly_manpower, -25.0,
        "cache intentionally stale; no private refresh may authorize the consumer"
    );
    assert_eq!(live_weekly_manpower(&w, CountryId(0)).unwrap(), 14.0);
    let before = total(&w, 0);
    tick_weekly_manpower(&mut w).unwrap();
    assert_eq!(total(&w, 0) - before, 2_000_000);
}
#[cfg(feature = "real-data-tests")]
#[test]
fn weekly_manpower_native_positive_negative_ideas_use_actual_script_and_modifier_pipeline() {
    let (seed, _) = aoww_core::testkit::real_world(WarMode::None).expect("installed native positive/negative sources required");
    for (tag, idea, delta) in [("ENG", "ENG_desperate_defense_of_the_homeland", 150.0), ("FIN", "FIN_the_lapland_war", -180.0)] {
        let mut w = seed.clone();
        let c = w.st.tag_lookup[tag];
        assert!(!w.politics.ideas[c as usize].iter().any(|id| id == idea));
        let before = w.countries.country_mods[c as usize].weekly_manpower;
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_ideas = {idea}")), c);
        assert!(w.politics.ideas[c as usize].iter().any(|id| id == idea));
        assert_eq!(w.countries.country_mods[c as usize].weekly_manpower, before + delta);
        // Explicit midcampaign spirit grant through the formal effect, not natural political prerequisites.
        let before_pool = total(&w, c as usize);
        let net = live_weekly_manpower(&w, CountryId(c)).unwrap();
        tick_weekly_manpower(&mut w).unwrap();
        assert_eq!(total(&w, c as usize) - before_pool, ((net * 1_000_000.0).round() as i128).div_euclid(7));
        let bytes = full(&w);
        let mut loaded = w.clone();
        aoww_core::testkit::load_complete(&mut loaded, bytes.clone()).unwrap();
        assert!(bytes == full(&loaded));
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("remove_ideas = {idea}")), c);
        assert_eq!(w.countries.country_mods[c as usize].weekly_manpower, before);
    }
}

#[test]
fn weekly_manpower_raw_selected_metadata_unknown_and_unrelated_keys() {
    let raw = |body: &str| aoww_core::modifiers::FixedModifiers::native_from_script(&script(body));
    assert_eq!(raw("weekly_manpower = missing_weekly").get("weekly_manpower"), Some(None));
    assert_eq!(raw("weekly_manpower = -25").get("weekly_manpower"), Some(Some(-2_500_000)));
    let (base, _) = aoww_core::testkit::world(WarMode::None);
    let mut idea = base.clone();
    scalar_source(&mut idea, 0, 0.0);
    let def = Arc::make_mut(&mut Arc::make_mut(&mut idea.st).idea_data).ideas.get_mut("weekly_scalar_fixture_0").unwrap();
    def.modifiers.remove("weekly_manpower");
    def.ideology_acceptance = raw("weekly_manpower = unknown_weekly");
    assert!(live_weekly_manpower(&idea, CountryId(0)).is_err(), "selected unresolved raw cannot become absent zero");
    let def = Arc::make_mut(&mut Arc::make_mut(&mut idea.st).idea_data).ideas.get_mut("weekly_scalar_fixture_0").unwrap();
    def.ideology_acceptance = raw("starting_compliance = unrelated_unknown");
    assert_eq!(live_weekly_manpower(&idea, CountryId(0)).unwrap(), 0.0);
    let def = Arc::make_mut(&mut Arc::make_mut(&mut idea.st).idea_data).ideas.get_mut("weekly_scalar_fixture_0").unwrap();
    def.ideology_acceptance = raw("weekly_manpower = 1e-3");
    def.modifiers.insert("weekly_manpower".into(), 0.001);
    assert!(
        live_weekly_manpower(&idea, CountryId(0)).is_err(),
        "unresolved selected metadata cannot be authorized by a partial numeric projection"
    );
    let mut leader = base.clone();
    leader.people.country_leaders[0] = Some(aoww_core::game_data::LeaderInfo { traits: vec!["weekly_trait".into()], ..Default::default() });
    let st = Arc::make_mut(&mut leader.st);
    Arc::make_mut(&mut st.leader_acceptance).insert("weekly_trait".into(), raw("weekly_manpower = unknown_weekly"));
    Arc::make_mut(&mut st.leader_traits).insert("weekly_trait".into(), vec![("weekly_manpower".into(), 7.0)]);
    assert!(live_weekly_manpower(&leader, CountryId(0)).is_err());
    Arc::make_mut(&mut Arc::make_mut(&mut leader.st).leader_acceptance)
        .insert("weekly_trait".into(), raw("starting_compliance = unrelated_unknown"));
    assert_eq!(live_weekly_manpower(&leader, CountryId(0)).unwrap(), 7.0);
    let mut tech = base.clone();
    let at = tech.st.tech.techs.len();
    Arc::make_mut(&mut Arc::make_mut(&mut tech.st).tech).techs.push(aoww_core::tech::Technology {
        id: "weekly_raw_tech".into(),
        ideology_acceptance: raw("weekly_manpower = unknown_weekly"),
        ..Default::default()
    });
    tech.research.researched[0].resize(at + 1, false);
    tech.research.researched[0][at] = true;
    assert!(live_weekly_manpower(&tech, CountryId(0)).is_err());
    Arc::make_mut(&mut Arc::make_mut(&mut tech.st).tech).techs[at].country_modifiers.weekly_manpower = 7.0;
    assert!(live_weekly_manpower(&tech, CountryId(0)).is_err(), "partial typed technology cannot authorize unresolved selected metadata");
    Arc::make_mut(&mut Arc::make_mut(&mut tech.st).tech).techs[at].ideology_acceptance = raw("weekly_manpower = 7");
    assert_eq!(live_weekly_manpower(&tech, CountryId(0)).unwrap(), 7.0);
    let mut doctrine = base;
    Arc::make_mut(&mut Arc::make_mut(&mut doctrine.st).doctrine_data).nodes.insert(
        "weekly_raw_doctrine".into(),
        aoww_core::doctrines::DoctrineNode {
            id: "weekly_raw_doctrine".into(),
            ideology_acceptance: vec![raw("weekly_manpower = unknown_weekly")],
            ..Default::default()
        },
    );
    doctrine.research.doctrines.grand_doctrines[0].push("weekly_raw_doctrine".into());
    assert!(live_weekly_manpower(&doctrine, CountryId(0)).is_err());
    Arc::make_mut(&mut Arc::make_mut(&mut doctrine.st).doctrine_data).nodes.get_mut("weekly_raw_doctrine").unwrap().ideology_acceptance =
        vec![raw("starting_compliance = unrelated_unknown")];
    assert_eq!(live_weekly_manpower(&doctrine, CountryId(0)).unwrap(), 0.0);
}
#[test]
fn weekly_manpower_live_mixed_sources_no_doublecount_enable_and_unknown() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.session.human_country = Some(0);
    w.training_state.recruit_manual[0] = true;
    w.focus.manual[0] = true;
    w.politics.political_power[0] = 100_000;
    scalar_source(&mut w, 0, 14.0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_variable = { weekly_people = 7 } set_variable = { weekly_dynamic = -7 } set_country_flag = weekly_enabled"),
        0,
    );
    let d = decision(&mut w, "weekly_people", 7);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::TakeDecision { owner: CountryId(0), decision: d }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::TakeDecision { owner: CountryId(0), decision: d })],
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("weekly_live".into(), script("enable = { has_country_flag = weekly_enabled } weekly_manpower = weekly_dynamic"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_dynamic_modifier = { modifier = weekly_live }"), 0);
    assert!(w.countries.country_dynamic_mods[0].contains("weekly_live"));
    assert_eq!(w.countries.country_mods[0].weekly_manpower, 21.0);
    assert_eq!(live_weekly_manpower(&w, CountryId(0)).unwrap(), 14.0, "14idea+7decision-7DM, never cache+live");
    let before = total(&w, 0);
    tick_weekly_manpower(&mut w).unwrap();
    assert_eq!(total(&w, 0) - before, 2_000_000);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { weekly_people = -7 }"), 0);
    assert_eq!(live_weekly_manpower(&w, CountryId(0)).unwrap(), 0.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { weekly_dynamic = 14 }"), 0);
    assert_eq!(live_weekly_manpower(&w, CountryId(0)).unwrap(), 21.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_variable = weekly_dynamic"), 0);
    assert!(live_weekly_manpower(&w, CountryId(0)).is_err(), "DM scalar unknown must propagate country_script_number None");
    let before = (w.pools.manpower.clone(), w.countries.trickle_carry.clone());
    assert!(tick_weekly_manpower(&mut w).is_err());
    assert_eq!((w.pools.manpower.clone(), w.countries.trickle_carry.clone()), before);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clr_country_flag = weekly_enabled"), 0);
    assert_eq!(live_weekly_manpower(&w, CountryId(0)).unwrap(), 7.0, "disabled source must not read its missing variable");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("weekly_live".into(), script("enable = { unsupported_weekly_gate = yes } weekly_manpower = 7"));
    assert!(live_weekly_manpower(&w, CountryId(0)).is_err());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_dynamic_modifier = weekly_live"), 0);
    assert_eq!(live_weekly_manpower(&w, CountryId(0)).unwrap(), 7.0);
    let bytes = full(&w);
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes.clone()).unwrap();
    assert!(bytes == full(&loaded));
    // A second variable change AFTER load must reach both real daily consumers, no refresh.
    for x in [&mut w, &mut loaded] {
        aoww_core::script::effect_dispatch::run_effects(x, &script("set_variable = { weekly_people = -14 }"), 0);
        assert_eq!(live_weekly_manpower(x, CountryId(0)).unwrap(), 0.0);
    }
    let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let p8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    p1.install(|| aoww_core::sim::world_day::step_day(&mut w));
    p8.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    let a = full(&w);
    let b = full(&loaded);
    assert!(a == b, "mixed-source fullHeader1/8 bytes differ {} vs {}", a.len(), b.len());
}
#[cfg(feature = "real-data-tests")]
#[test]
fn weekly_manpower_native_country_dynamic_variable_header_and_live_continuation() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native ITA DM definition required");
    let c = w.st.tag_lookup["ITA"];
    w.session.human_country = Some(c);
    let id = "ITA_peace_keepers_of_europe";
    let key = "ITA_peace_keepers_weekly_manpower";
    let block = &w.st.intel_data.visibility.dynamic_modifiers[id];
    assert_eq!(block.get("weekly_manpower").and_then(|v| v.as_str()), Some(key));
    let baseline = live_weekly_manpower(&w, CountryId(c)).unwrap();
    assert!(!w.countries.country_dynamic_mods[c as usize].contains(id));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("set_variable = {{ {key} = 28 }} add_dynamic_modifier = {{ modifier = {id} }}")),
        c,
    );
    assert!(w.countries.country_dynamic_mods[c as usize].contains(id));
    assert_eq!(live_weekly_manpower(&w, CountryId(c)).unwrap(), baseline + 28.0);
    let bytes = full(&w);
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes.clone()).unwrap();
    assert!(bytes == full(&loaded));
    let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let p8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    p1.install(|| aoww_core::sim::world_day::step_day(&mut w));
    p8.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    let a = full(&w);
    let b = full(&loaded);
    assert!(a == b, "native DM positive continuation differs {} vs {}", a.len(), b.len());
    for x in [&mut w, &mut loaded] {
        aoww_core::script::effect_dispatch::run_effects(x, &script(&format!("set_variable = {{ {key} = -14 }}")), c);
        assert_eq!(live_weekly_manpower(x, CountryId(c)).unwrap(), baseline - 14.0);
    }
    p1.install(|| aoww_core::sim::world_day::step_day(&mut w));
    p8.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
    let a = full(&w);
    let b = full(&loaded);
    assert!(a == b, "native DM negative continuation differs {} vs {}", a.len(), b.len());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("clear_variable = {key}")), c);
    assert!(live_weekly_manpower(&w, CountryId(c)).is_err());
    let before = (w.pools.manpower.clone(), w.countries.trickle_carry.clone());
    assert!(tick_weekly_manpower(&mut w).is_err());
    assert_eq!((w.pools.manpower.clone(), w.countries.trickle_carry.clone()), before);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("remove_dynamic_modifier = {id}")), c);
    assert_eq!(live_weekly_manpower(&w, CountryId(c)).unwrap(), baseline);
}
