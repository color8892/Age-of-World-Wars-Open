//! Tests extracted from `aoww-core` inline `#[cfg(test)]` modules that assert on `crate::query` / `crate::map_colors`.

use aoww_core::sim::{CountryId, EquipmentType, ProductionLine, ResearchEligibility, WarMode, World, res};
use aoww_core::testkit::{real_world, script, world};
use aoww_world::types::NavalMission;
use std::sync::Arc;

#[test]
fn resource_rewards_change_output_triggers_and_current_snapshot() {
    let (mut w, _) = world(WarMode::None);
    let before_oil = aoww_core::sim::resource_effects::state_resource_deposits(&w, 0)[res::OIL];
    let before_snap = crate::query::take_snapshot(&aoww::query::RULES, &w).state_resource_totals[0];
    let id = w.st.states[0].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_resource = {{ type = oil amount = 8 state = {id} }}")),
        0,
    );
    assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&w, 0)[res::OIL], before_oil + 8);
    assert_eq!(aoww_core::sim::trade::resource_production(&w)[0][res::OIL], before_oil + 8);
    assert_eq!(crate::query::take_snapshot(&aoww::query::RULES, &w).state_resource_totals[0], before_snap + 8);
}

#[test]
fn offsite_capacity_matches_the_gui_summary() {
    let (mut w, _) = world(WarMode::None);
    let before = aoww_core::sim::cmd_economy::military_factory_counts(&w)[0];
    w.buildings.offsite_buildings[0][1] += 7;
    assert_eq!(aoww_core::sim::cmd_economy::military_factory_counts(&w)[0], before + 7);
    assert_eq!(crate::query::take_snapshot(&aoww::query::RULES, &w).factories[0].1 as u32, before + 7);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn cosmetic_colors_use_real_definitions_and_keep_snapshot_palette_stable() {
    let Some((mut w, data)) = real_world(WarMode::None) else {
        return;
    };
    let hun = data.tag("HUN").unwrap();
    assert_eq!(data.cosmetic_colors.get("INS_HOL"), Some(&[176, 90, 70]));
    assert_eq!(data.cosmetic_colors.get("HUN_EMPIRE"), Some(&[194, 198, 215]));
    let original = aoww_core::sim::cosmetic_tags::country_color(&w, aoww_core::sim::CountryId(hun));
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::testkit::set_cosmetic_tag(&mut w, hun, Some("HUN_EMPIRE")));
    assert_eq!(aoww_core::sim::cosmetic_tags::country_color(&w, aoww_core::sim::CountryId(hun)), [194, 198, 215]);
    assert_eq!(aoww_core::sim::cosmetic_tags::country_ui_color(&w, aoww_core::sim::CountryId(hun)), [255; 3]);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let province = w.capital[hun as usize].index();
    assert_eq!(snap.controller[province], hun);
    assert_eq!(crate::map_colors::province_colors(&w.st, &snap, crate::view::MapMode::Political)[province], 0xc2c6d7);
    assert!(aoww_core::testkit::set_cosmetic_tag(&mut w, hun, Some("missing_cosmetic_color")));
    assert_eq!(aoww_core::sim::cosmetic_tags::country_color(&w, aoww_core::sim::CountryId(hun)), original);
    // A renderer's immutable snapshot keeps its own presentation even after a script changes the world.
    assert_eq!(crate::map_colors::province_colors(&w.st, &snap, crate::view::MapMode::Political)[province], 0xc2c6d7);
    assert!(aoww_core::testkit::set_cosmetic_tag(&mut w, hun, None));
    assert_eq!(aoww_core::sim::cosmetic_tags::country_color(&w, aoww_core::sim::CountryId(hun)), original);
    assert_eq!(aoww_core::sim::cosmetic_tags::country_ui_color(&w, aoww_core::sim::CountryId(hun)), w.st.country_ui_color[hun as usize]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

fn market() -> World {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    data.states.iter_mut().find(|s| s.owner == Some(2)).unwrap().resources[res::TUNGSTEN] = 32;
    data.autonomy_states.iter_mut().find(|t| t.id == "autonomy_puppet").unwrap().extra_trade_to_overlord = 0.5;
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root = temp.join(format!("aoww-query-trade-model-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(
        root.join("equipment.txt"),
        r#"equipments = {
        artillery_equipment = { is_archetype = yes build_cost_ic = 1.0 resources = { tungsten = 1 } }
        artillery_equipment_1 = { archetype = artillery_equipment year = 1936 }
    }"#,
    )
    .unwrap();
    data.equipment = aoww_core::equipment::load(&root).unwrap();
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(root).unwrap();
    data.tech.id_to_index.insert("fixture_market_artillery".into(), 0);
    data.tech.techs.push(aoww_core::tech::Technology {
        id: "fixture_market_artillery".into(),
        enables: vec!["artillery_equipment_1".into()],
        ..Default::default()
    });
    data.history[1].technologies.push("fixture_market_artillery".into());
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    for lines in &mut w.production.production_lines {
        lines.clear();
    }
    w.production.production_lines[1].push(ProductionLine {
        id: 1,
        equipment_type: EquipmentType::Artillery,
        factories: 10,
        efficiency: 1000,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    });
    assert_eq!(
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Artillery)
            .unwrap()
            .equipment,
        "artillery_equipment_1"
    );
    w
}

#[test]
fn yesterdays_ai_deals_do_not_block_a_manual_contract() {
    let mut w = market();
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 8, "the AI buyer took the whole open offer");
    assert_eq!(crate::query::trade_offers(&aoww::query::RULES, &w, 0)[2][res::TUNGSTEN], 8, "the AI deal is re-picked after manual ones");
    aoww_core::sim::trade::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
    assert_eq!(w.commerce.trade.trades[0].len(), 1);
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 8);
    assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 0);
}

#[test]
fn an_overlord_contract_on_the_private_share_leaves_the_open_offer_to_others() {
    let mut w = market();
    w.diplomacy.subjects.overlord[2] = Some(0);
    w.diplomacy.subjects.autonomy_state[2] = "autonomy_puppet".into();
    aoww_core::sim::trade::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
    assert_eq!(crate::query::trade_offers(&aoww::query::RULES, &w, 1)[2][res::TUNGSTEN], 8);
    aoww_core::sim::trade::add_trade(&mut w, aoww_types::CountryId(1), aoww_types::CountryId(2), res::TUNGSTEN as u8);
    assert_eq!(w.commerce.trade.trades[1].len(), 1, "the open offer is still there");
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 8);
    assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 8);
}

#[test]
fn closed_export_rule_is_shared_by_market_and_manual_admission() {
    let mut w = market();
    w.countries.country_mods[2].add("min_export", 0.0);
    aoww_core::sim::trade::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
    assert!(w.commerce.trade.trades[0].is_empty());
    assert_eq!(crate::query::trade_offers(&aoww::query::RULES, &w, 0)[2][res::TUNGSTEN], 0);
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(w.commerce.trade.res_exported[2][res::TUNGSTEN], 0);
    assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_extra_trade_share_is_open_to_the_overlord_only_and_the_books_count_the_bigger_deals() {
    let Some((mut w, _)) = real_world(WarMode::None) else { return };
    let production = aoww_core::sim::trade::resource_production(&w);
    let (s, m, r) = (0..w.st.n_countries as u16)
        .find_map(|s| {
            let m = w.diplomacy.subjects.overlord[s as usize]?;
            (0..res::N).find(|&r| production[s as usize][r] >= 100).map(|r| (s, m, r))
        })
        .expect("a subject with resources at the start");
    let made = production[s as usize][r];
    w.diplomacy.subjects.autonomy_state[s as usize] = "autonomy_puppet".into();
    w.pools.convoys[m as usize] = 10_000;
    let share = w.countries.country_mods[s as usize].min_export_share(res::DEFAULT_MIN_EXPORT);
    let offered = (made as f32 * share) as i32;
    let other = (0..w.st.n_countries as u16).find(|&c| c != s && c != m && w.diplomacy.subjects.overlord[c as usize].is_none()).unwrap();
    let before = w.commerce.trade.trades[m as usize].len();
    aoww_core::sim::trade::add_trade(&mut w, aoww_types::CountryId(m), aoww_types::CountryId(s), r as u8);
    assert_eq!(w.commerce.trade.trades[m as usize].len(), before + 1, "the deal is made");
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(w.commerce.trade.res_imported[m as usize][r], 80, "one factory buys 80 units from a puppet");
    let kept_back = made - offered;
    if kept_back >= 8 {
        let seen = crate::query::trade_offers(&aoww::query::RULES, &w, other);
        assert!(seen[s as usize][r] <= offered, "the kept-back share is not on the open market");
    }
}

#[test]
fn named_physical_port_initial_unknown_position_requires_hold_and_query_counts_once() {
    use aoww_core::naval_ship_catalog::ShipRole;
    use aoww_core::naval_ship_runtime::{ShipDraft, ShipRuntime};
    use aoww_core::sim::NONE;
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[port as usize] = 1;
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "physical_fixture_hull".into(),
            variant: None,
            name: "Physical location".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] = 1;
    let engine = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let zone = w.st.coastal_sea_zone[port as usize];
    assert_ne!(zone, NONE);
    assert_eq!(crate::query::app::naval_zone_intel(&aoww::query::RULES, &w, 0, zone).own_based_ships, 1);
    w.naval.navigation_runtime.fleets.clear();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == engine).unwrap().mission = NavalMission::Patrol;
    assert_eq!(aoww_core::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
    assert_eq!(crate::query::app::naval_zone_intel(&aoww::query::RULES, &w, 0, zone).own_based_ships, 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn research_eligibility_snapshot_reflects_allow_denied_and_allowed() {
    let Some((w, data)) = real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let supersonic = w.st.tech.id_to_index.get("supersonic_small_airframe").copied().expect("supersonic_small_airframe must exist");
    let inf = (0..w.st.tech.techs.len() as u16)
        .find(|&t| aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), t) == ResearchEligibility::Allowed)
        .expect("GER has an eligible real technology");
    let preview = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(ger), inf).expect("preview days available");
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(ger));
    assert_eq!(snap.research_eligibility[supersonic as usize], ResearchEligibility::AllowDenied);
    assert_eq!(snap.research_preview_days[supersonic as usize], None);
    assert_eq!(snap.research_eligibility[inf as usize], ResearchEligibility::Allowed);
    assert_eq!(snap.research_preview_days[inf as usize], Some(preview));
}
