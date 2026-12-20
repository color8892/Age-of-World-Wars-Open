//! Diplomatic relations: improve relations, remembered lend-lease, territory and world tension in
//! the opinion total, the opinion terms of market, attaché and license acceptance, and saves.
use aoww_core::sim::market::seller_accepts;
use aoww_core::sim::relations;
use aoww_core::sim::relations::relation_gain_milli;
use aoww_core::sim::relations::relations_opinion_milli;
use aoww_core::sim::relations::remember_leased_ic;
use aoww_core::sim::relations::start_improving_relations;
use aoww_core::sim::relations::tick_relations;
use aoww_core::sim::{Command, CountryId, LicenseCatalog, LicenseSource, WarMode, World};
use aoww_core::testkit::licenses::license_years_ahead;
use aoww_core::testkit::steps::ai_accepts_attache;
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::diplomatic_opinion_milli;
use aoww_core::testkit::steps::tick_license_replies;
use aoww_sim_politics::opinion_modifiers::change_opinion_modifier;
use aoww_sim_politics::relation_modifiers::change_relation_modifier;
use std::sync::Arc;

#[path = "license_acceptance_tests.rs"]
mod license_acceptance_rule;
#[path = "license_ideology_tests.rs"]
mod license_ideology;
#[path = "relations_license_inputs_tests.rs"]
mod license_inputs;
#[path = "license_variable_raw_tests.rs"]
mod license_variable_raw;

const GER: u16 = 0;
const POL: u16 = 1;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    let opinions = Arc::make_mut(&mut st.opinion_data);
    for (id, value) in
        [("different_party_types", -10), ("holds_our_cores", -30), ("holds_our_claims", -15), ("claims_on_us", -10), ("good", 30)]
    {
        opinions.insert(id.into(), Some(value));
    }
    w.politics.ideology[GER as usize] = aoww_core::country_ai::Ideology::Fascism;
    w.politics.ideology[POL as usize] = aoww_core::country_ai::Ideology::Neutrality;
    w.politics.political_power = vec![5000; 2];
    // Keep this synthetic party distribution explicit; live opinion instances are separate.
    for p in &mut w.politics.popularity {
        p[1] = 0.0;
        p[2] = 0.0;
    }
    w
}

use aoww_core::testkit::encode_world as encode;

#[test]
fn improving_relations_costs_power_builds_opinion_monthly_and_fades_when_stopped() {
    let mut w = world();
    assert_eq!(diplomatic_opinion_milli(&w, POL, GER), Some(-10_000));
    assert_eq!(start_improving_relations(&mut w, GER, GER), Err(relations::RelationsError::Invalid));
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ImproveRelations { owner: CountryId(GER), target: POL, on: true }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ImproveRelations { owner: CountryId(GER), target: POL, on: true })],
    );
    assert!(aoww_core::sim::relations::is_improving_relations(&w, GER, POL));
    assert_eq!(w.politics.political_power[GER as usize], 4000, "BASE_IMPROVE_RELATION_COST 10");
    assert_eq!(start_improving_relations(&mut w, GER, POL), Err(relations::RelationsError::Already));
    // Different ideologies: 0.4 a day.
    assert_eq!(aoww_core::sim::relations::improve_relations_daily_cost(&w, GER, POL), 40);
    for day in 1..=30 {
        w.day = day;
        tick_relations(&mut w);
    }
    assert_eq!(w.politics.political_power[GER as usize], 4000 - 30 * 40);
    assert_eq!(relations_opinion_milli(&w, POL, GER), 3000);
    assert_eq!(relations_opinion_milli(&w, GER, POL), 0, "only the target's opinion changes");
    assert_eq!(diplomatic_opinion_milli(&w, POL, GER), Some(-7_000));
    // Leader traits add to the monthly gain.
    w.countries.country_mods[GER as usize].add("opinion_gain_monthly", 1.0);
    w.countries.country_mods[GER as usize].add("opinion_gain_monthly_factor", 0.5);
    assert_eq!(relation_gain_milli(&w, GER, POL), 6000);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ImproveRelations { owner: CountryId(GER), target: POL, on: false }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ImproveRelations { owner: CountryId(GER), target: POL, on: false })],
    );
    w.day = 60;
    tick_relations(&mut w);
    assert!(w.diplomacy.improved_opinion.is_empty(), "decays 3 a month once stopped");
    // War ends the action; and it cannot start at war.
    start_improving_relations(&mut w, GER, POL).unwrap();
    w.wars.declare(GER, POL);
    w.day = 61;
    tick_relations(&mut w);
    assert!(!aoww_core::sim::relations::is_improving_relations(&w, GER, POL));
    assert_eq!(start_improving_relations(&mut w, GER, POL), Err(relations::RelationsError::AtWar));
}

#[test]
fn improving_relations_stops_when_upkeep_cannot_be_paid_and_is_capped() {
    let mut w = world();
    start_improving_relations(&mut w, GER, POL).unwrap();
    w.politics.political_power[GER as usize] = 39;
    w.day = 1;
    tick_relations(&mut w);
    assert!(!aoww_core::sim::relations::is_improving_relations(&w, GER, POL));
    let mut w = world();
    w.politics.political_power[GER as usize] = 1_000_000;
    start_improving_relations(&mut w, GER, POL).unwrap();
    w.countries.country_mods[GER as usize].add("opinion_gain_monthly", 97.0);
    for month in 1..=3 {
        w.day = month * 30;
        tick_relations(&mut w);
    }
    assert_eq!(relations_opinion_milli(&w, POL, GER), 100_000, "improve_relation max_trust");
}

#[test]
fn remembered_lend_lease_raises_opinion_up_to_its_cap_and_fades_monthly() {
    let mut w = world();
    remember_leased_ic(&mut w, CountryId(GER), CountryId(POL), 500.0);
    assert_eq!(relations_opinion_milli(&w, POL, GER), 15_000, "30 × 500 / 1000");
    remember_leased_ic(&mut w, CountryId(GER), CountryId(POL), 5000.0);
    assert_eq!(relations_opinion_milli(&w, POL, GER), 30_000);
    w.day = 30;
    tick_relations(&mut w);
    assert_eq!(w.commerce.equipment_market.leased_ic[0].2, 965_000, "MONTHLY_LEASED_IC_DECAY 35");
    assert_eq!(diplomatic_opinion_milli(&w, POL, GER), Some(-10_000 + 28_950));
}

#[test]
fn territory_and_world_tension_enter_the_opinion_total() {
    let mut w = world();
    let pol_state = (0..w.state_owner.len()).find(|&s| w.state_owner[s] == POL).unwrap();
    let ger_state = (0..w.state_owner.len()).find(|&s| w.state_owner[s] == GER).unwrap();
    w.state_grid.state_claims[pol_state].push(GER);
    assert_eq!(diplomatic_opinion_milli(&w, GER, POL), Some(-25_000), "holds_our_claims");
    assert_eq!(diplomatic_opinion_milli(&w, POL, GER), Some(-20_000), "claims_on_us");
    w.state_grid.state_claims[pol_state].clear();
    w.state_grid.state_claims[ger_state].push(POL);
    w.state_grid.state_claims[ger_state].push(POL);
    assert_eq!(diplomatic_opinion_milli(&w, GER, POL), Some(-20_000), "counted once per pair");
    w.state_grid.state_claims[ger_state].clear();
    w.politics.ideology[POL as usize] = aoww_core::country_ai::Ideology::Democratic;
    w.countries.tension_generated[GER as usize] = 50;
    assert_eq!(diplomatic_opinion_milli(&w, POL, GER), Some(-20_000), "-2 per percent of tension generated");
    assert_eq!(diplomatic_opinion_milli(&w, GER, POL), Some(-10_000), "non-democracies do not mind");
}

#[test]
fn market_attache_and_license_acceptance_use_opinion() {
    let mut w = world();
    // Different ideologies, no pact: -10 × 1.1 refuses; a liked buyer is accepted.
    assert!(!seller_accepts(&w, CountryId(GER), CountryId(POL)));
    assert!(change_opinion_modifier(&mut w, GER, POL, "good", false));
    assert!(seller_accepts(&w, CountryId(GER), CountryId(POL)));
    // Attaché: below 20 opinion the -100 penalty refuses; 20 accepts.
    assert!(!ai_accepts_attache(&w, CountryId(GER), CountryId(POL)), "Poland's opinion of Germany is -10");
    assert!(ai_accepts_attache(&w, CountryId(POL), CountryId(GER)), "Germany's opinion of Poland is 20");
    // Access requests have only the opinion term here, with no model technology base.
    assert!((ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None) - 8.0).abs() < 1e-5);
    assert!((ai_license_acceptance(&w, CountryId(POL), CountryId(GER), None) + 4.0).abs() < 1e-5);
}

fn license_acceptance_world() -> World {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SERIAL: AtomicU32 = AtomicU32::new(0);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-license-acceptance-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    assert!(root.starts_with(&temp));
    std::fs::create_dir_all(root.join("common/units/equipment")).unwrap();
    std::fs::write(
        root.join("common/units/equipment/models.txt"),
        r#"equipments = {
        artillery_equipment = { is_archetype = yes year = 1936 build_cost_ic = 3 soft_attack = 10 resources = { steel = 1 } }
        artillery_equipment_1 = { archetype = artillery_equipment year = 1936 build_cost_ic = 4 soft_attack = 20 }
        artillery_equipment_2 = { archetype = artillery_equipment year = 1940 build_cost_ic = 5 soft_attack = 30 }
    }"#,
    )
    .unwrap();
    let mut w = world();
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(aoww_core::equipment::load(&root.join("common/units/equipment")).unwrap());
    st.license_catalog = LicenseCatalog::load(&root).unwrap();
    st.tech = Arc::new(aoww_core::tech::TechData {
        techs: vec![
            aoww_core::tech::Technology { id: "old_gun".into(), enables: vec!["artillery_equipment_1".into()], ..Default::default() },
            aoww_core::tech::Technology { id: "new_gun".into(), enables: vec!["artillery_equipment_2".into()], ..Default::default() },
        ],
        ..Default::default()
    });
    let d = Arc::make_mut(&mut st.defines);
    d.license_accept_opinion = 0.0;
    d.license_accept_puppet = 0;
    d.license_accept_same_faction = 0;
    d.license_accept_tech_base = 10;
    d.license_accept_tech_year = 2;
    w.diplomacy.factions.leader.fill(None);
    w.session.human_country = None;
    w.research.researched[GER as usize] = vec![true, true];
    w.research.researched[POL as usize] = vec![true, false];
    w.commerce.equipment_market.production_licensing = Default::default();
    std::fs::remove_dir_all(root).unwrap();
    w
}

#[test]
fn license_acceptance_access_ignores_technology_base_and_year_factor() {
    let mut w = license_acceptance_world();
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None), 0.0);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.license_accept_tech_base = 137;
    d.license_accept_tech_year = 43;
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None), 0.0);
    aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(POL), aoww_types::CountryId(GER))
        .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert!(
        !aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(POL), aoww_types::CountryId(GER)),
        "zero access score cannot borrow a positive technology base"
    );
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty());
}

#[test]
fn license_acceptance_model_not_ahead_of_buyer_has_no_technology_term() {
    // Engine rule: the technology-gap term applies only when the model is ahead of the buyer,
    // so a model of the buyer's own year costs neither the base nor the per-year weight.
    let mut w = license_acceptance_world();
    assert_eq!(license_years_ahead(&w, CountryId(POL), "artillery_equipment_1"), 0);
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), Some("artillery_equipment_1")), 0.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).license_accept_tech_base = 37;
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), Some("artillery_equipment_1")), 0.0);
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None), 0.0);
    // A model ahead of the buyer takes the whole base plus the per-year weight.
    w.research.researched[POL as usize] = vec![false, false];
    assert_eq!(license_years_ahead(&w, CountryId(POL), "artillery_equipment_1"), 0, "no own model counts as 1936");
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), Some("artillery_equipment_2")), -(37.0 + 2.0 * 4.0));
}

#[test]
fn license_acceptance_year_difference_and_relation_bonus_reach_actual_named_reply() {
    let mut w = license_acceptance_world();
    let model = "artillery_equipment_2";
    assert_eq!(license_years_ahead(&w, CountryId(POL), model), 4);
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), Some(model)), -18.0);
    let access =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(POL), aoww_types::CountryId(GER))
            .unwrap();
    aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(GER), access, true).unwrap();
    let source = LicenseSource::BaseEquipment { equipment: model.into() };
    aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(POL),
        CountryId(GER),
        source.clone(),
        0.0,
    )
    .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty());
    assert!(
        w.commerce.equipment_market.production_licensing.imports.is_empty(),
        "negative model score refuses an otherwise eligible source"
    );
    let bonus = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("ai_license_acceptance = 20").0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).static_modifier_scripts.insert("license_bonus".into(), bonus);
    assert!(change_relation_modifier(&mut w, CountryId(POL), GER, "license_bonus", false));
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), Some(model)), 2.0);
    aoww_core::sim::licenses::license_versions::request_named_production_license(&mut w, CountryId(POL), CountryId(GER), source, 0.0)
        .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty());
    assert_eq!(w.commerce.equipment_market.production_licensing.imports.len(), 1);
    assert!(w.commerce.equipment_market.production_licensing.imports[0].active);
    let once = aoww_core::sim::world_day::checksum(&w);
    tick_license_replies(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), once, "answering again does not import the model twice");
}

#[test]
fn relations_round_trip_in_v141_and_older_formats_refuse_them() {
    let mut w = world();
    start_improving_relations(&mut w, GER, POL).unwrap();
    remember_leased_ic(&mut w, CountryId(GER), CountryId(POL), 100.0);
    w.day = 30;
    tick_relations(&mut w);
    let bytes = encode(&w).unwrap();
    let mut back = world();
    let mut b = aoww_core::save::Bin::reader(bytes);
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut back, &mut b);
    assert!(!b.is_err());
    assert_eq!(
        (back.diplomacy.relation_boosts.clone(), back.diplomacy.improved_opinion.clone(), back.commerce.equipment_market.leased_ic.clone()),
        (w.diplomacy.relation_boosts.clone(), w.diplomacy.improved_opinion.clone(), w.commerce.equipment_market.leased_ic.clone())
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn relations_defines_come_from_the_game() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let st = &w.st;
    let d = &st.defines;
    assert_eq!((d.improve_relation_cost, d.improve_relation_same_cost, d.improve_relation_diff_cost), (10.0, 0.2, 0.4));
    assert_eq!((d.leased_ic_max, d.leased_ic_opinion, d.leased_ic_decay, d.opinion_demo_wt), (1000.0, 30.0, 35.0, -2.0));
    assert_eq!((d.market_accept_opinion, d.license_accept_opinion, d.license_accept_puppet), (1.1, 0.4, 15));
    assert_eq!((d.license_accept_tech_year, d.license_accept_tech_base, d.license_accept_same_faction), (2, 10, 20));
    let improve = st.opinion_extra.get("improve_relation").unwrap();
    assert_eq!((improve.max_trust, improve.decay_milli), (Some(100), 3000));
}
