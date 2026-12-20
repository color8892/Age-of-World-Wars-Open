//! Native bilateral relation modifiers flowing through licenses and real MIC production.
use crate::sim::CountryId;
use crate::sim::LicenseSource;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::testkit::scenarios::licensed_equipment_production_speed;
use aoww_core::testkit::scenarios::named_license_civs_paid;
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::license_line_speed;
use aoww_core::testkit::steps::relation_license_modifier;
use aoww_sim_politics::relation_modifiers::change_relation_modifier;
use std::sync::Arc;

const MODEL: &str = "artillery_equipment_2";

use crate::testkit::script;

fn add_definition(w: &mut World, id: &str, text: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).static_modifier_scripts.insert(id.into(), script(text));
}

fn named_output_ic(w: &mut World, buyer: u16, line_id: u32, design_id: u32, days: usize) -> i128 {
    let cost =
        crate::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(buyer), design_id).unwrap().effective_ic_cost() as i128;
    let line = w.production.production_lines[buyer as usize].iter_mut().find(|line| line.id == line_id).unwrap();
    line.efficiency = 100;
    line.penalty = 0;
    line.progress = 0;
    let before = w.equipment.named_inventory.stock[buyer as usize].0.get(&design_id).copied().unwrap_or(0) as i128 * cost;
    for _ in 0..days {
        aoww_core::testkit::scenarios::production(w);
    }
    let line = w.production.production_lines[buyer as usize].iter().find(|line| line.id == line_id).unwrap();
    let after =
        w.equipment.named_inventory.stock[buyer as usize].0.get(&design_id).copied().unwrap_or(0) as i128 * cost + line.progress as i128;
    after - before
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native ROM/GER relation scripts and equipment catalog")]
fn native_rom_ger_relation_license_modifiers_reach_prices_speed_and_named_mic() {
    let world = crate::testkit::real_world(WarMode::None);
    if world.is_none() && std::env::var_os("AOWW_REQUIRE_DATA").is_some() {
        panic!("native relation/license flow test requires installed game data");
    }
    let Some((mut w, data)) = world else {
        return;
    };
    let (buyer, seller, other) = (data.tag("ROM").unwrap(), data.tag("GER").unwrap(), data.tag("FRA").unwrap());
    assert_eq!(w.st.equipment.year_of(MODEL), Some(1939));
    assert!(w.st.intel_data.static_modifier_scripts.contains_key("ROM_license_german_equipment"));

    w.diplomacy.relation_modifiers.clear();
    w.commerce.equipment_market.licenses.clear();
    w.diplomacy.factions.leader.fill(None);
    w.countries.country_mods[buyer as usize] = Default::default();
    w.countries.country_mods[seller as usize] = Default::default();
    w.research.researched[buyer as usize].fill(false);
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[seller as usize]) {
        if tech.enables.iter().any(|equipment| equipment == MODEL) {
            *done = true;
        }
    }

    // Keep the two ordinary licenses alive through all price and legacy-MIC samples.
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, MODEL, 1.0));
    // No sub-licensing: the buyer licenses the model back only once it has researched it. The
    // research is then withdrawn again so the price samples below keep the three-year gap; the
    // reverse licence already exists by then.
    assert!(
        !aoww_core::testkit::steps::create_license(&mut w, buyer, seller, MODEL, 1.0),
        "a model held only by licence is not licensed onward"
    );
    let unresearched = w.research.researched[buyer as usize].clone();
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[buyer as usize]) {
        if tech.enables.iter().any(|equipment| equipment == MODEL) {
            *done = true;
        }
    }
    assert!(aoww_core::testkit::steps::create_license(&mut w, buyer, seller, MODEL, 1.0));
    w.research.researched[buyer as usize] = unresearched;
    let buyer_license = w.commerce.equipment_market.licenses.iter().find(|l| l.licensor == seller && l.licensee == buyer).unwrap();
    let reverse_license = w.commerce.equipment_market.licenses.iter().find(|l| l.licensor == buyer && l.licensee == seller).unwrap();
    let buyer_price_before = crate::sim::licenses::license_cost(&w, buyer_license);
    let reverse_price_before = crate::sim::licenses::license_cost(&w, reverse_license);
    assert!(buyer_price_before > 0 && reverse_price_before > 0);

    add_definition(&mut w, "flow_synthetic_price", "valid_relation_trigger = { always = yes } license_purchase_cost = 0.25");
    assert!(change_relation_modifier(&mut w, CountryId(buyer), seller, "flow_synthetic_price", false));
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "license_purchase_cost"), Some(0.25));
    assert_eq!(relation_license_modifier(&w, CountryId(seller), buyer, "license_purchase_cost"), Some(0.0));
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), other, "license_purchase_cost"), Some(0.0));
    let buyer_price_after = crate::sim::licenses::license_cost(
        &w,
        w.commerce.equipment_market.licenses.iter().find(|l| l.licensor == seller && l.licensee == buyer).unwrap(),
    );
    let reverse_price_after = crate::sim::licenses::license_cost(
        &w,
        w.commerce.equipment_market.licenses.iter().find(|l| l.licensor == buyer && l.licensee == seller).unwrap(),
    );
    assert!(buyer_price_after > buyer_price_before, "synthetic bilateral price modifier reaches the buyer's live license cost");
    assert_eq!(reverse_price_after, reverse_price_before, "the opposite buyer/seller pair is isolated");
    assert!(change_relation_modifier(&mut w, CountryId(seller), buyer, "flow_synthetic_price", false));
    let both_directions = crate::sim::licenses::license_cost(
        &w,
        w.commerce.equipment_market.licenses.iter().find(|l| l.licensor == seller && l.licensee == buyer).unwrap(),
    );
    let reverse_price_after_add = crate::sim::licenses::license_cost(
        &w,
        w.commerce.equipment_market.licenses.iter().find(|l| l.licensor == buyer && l.licensee == seller).unwrap(),
    );
    assert_eq!(both_directions, buyer_price_after, "adding a reverse relation does not affect the first pair");
    assert!(reverse_price_after_add > reverse_price_before, "the same synthetic key applies to its own directed pair");
    assert!(change_relation_modifier(&mut w, CountryId(buyer), seller, "flow_synthetic_price", true));
    assert!(change_relation_modifier(&mut w, CountryId(seller), buyer, "flow_synthetic_price", true));

    let slot = w.st.equipment.kind_of(MODEL).unwrap().stock_slot().unwrap();
    let legacy_before = license_line_speed(&w, buyer as usize)[slot];
    let acceptance_before = ai_license_acceptance(&w, CountryId(seller), CountryId(buyer), None);

    // Import a true native base model before the bilateral relation is granted.
    let access =
        crate::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(buyer), aoww_types::CountryId(seller))
            .unwrap();
    crate::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(seller), access, true).unwrap();
    let request = crate::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(buyer),
        CountryId(seller),
        LicenseSource::BaseEquipment { equipment: MODEL.into() },
        1.0,
    )
    .unwrap();
    let (named_license, local_design) =
        crate::sim::license_imports::reply_named_production_license(&mut w, aoww_types::CountryId(seller), request, true).unwrap().unwrap();
    let named_before = licensed_equipment_production_speed(&w, CountryId(buyer), local_design);

    // Run the actual named production line once without the relation, then with it.
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[buyer as usize][1] = 1;
    w.buildings.state_mil.fill(0);
    w.commerce.trade.res_shortage[buyer as usize].fill(0.0);
    let line = crate::sim::equipment_designs::add_design_production(&mut w, CountryId(buyer), local_design, 1, 0.0, None, true).unwrap();
    let no_relation_output = named_output_ic(&mut w, buyer, line, local_design, 12);
    assert!(no_relation_output > 0, "the actual named line must make physical progress");

    assert!(change_relation_modifier(&mut w, CountryId(buyer), seller, "ROM_license_german_equipment", false));
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "ai_license_acceptance"), Some(20.0));
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "license_production_speed"), Some(0.25));
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "license_tech_difference_speed"), Some(0.25));
    assert_eq!(
        relation_license_modifier(&w, CountryId(buyer), seller, "license_purchase_cost"),
        Some(0.0),
        "the native zero is retained; this assertion pins the current adapter, not native price semantics"
    );
    assert!(
        named_license_civs_paid(&w, CountryId(buyer)) > 0,
        "the existing price adapter keeps its base; exact native interpretation of relation zero remains unverified"
    );
    assert_eq!(ai_license_acceptance(&w, CountryId(seller), CountryId(buyer), None), acceptance_before + 20.0);
    let years = 3.0_f64.min(w.st.defines.license_speed_max_years as f64);
    let expected_delta = 0.25 - years * w.st.defines.license_speed_per_year as f64 * 0.25;
    let legacy_with_relation = license_line_speed(&w, buyer as usize)[slot];
    let named_with_relation = licensed_equipment_production_speed(&w, CountryId(buyer), local_design);
    assert!((legacy_with_relation - legacy_before - expected_delta).abs() < 1e-8);
    assert!((named_with_relation - named_before - expected_delta).abs() < 1e-8);
    let relation_output = named_output_ic(&mut w, buyer, line, local_design, 12);
    assert!(relation_output > no_relation_output, "the active directed modifier changes actual named-line production");

    // Removing the relation restores both live speed consumers exactly.
    assert!(change_relation_modifier(&mut w, CountryId(buyer), seller, "ROM_license_german_equipment", true));
    assert!((license_line_speed(&w, buyer as usize)[slot] - legacy_before).abs() < 1e-9);
    assert!((licensed_equipment_production_speed(&w, CountryId(buyer), local_design) - named_before).abs() < 1e-9);

    // Keep the relation active while the named license is canceled. Inactive imports
    // retain their physical model but must use the no-license speed without the relation bonus.
    assert!(change_relation_modifier(&mut w, CountryId(buyer), seller, "ROM_license_german_equipment", false));
    w.day = w.day.saturating_add(w.st.defines.license_min_active_days);
    crate::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(buyer), named_license).unwrap();
    let inactive_speed = 1.0 + w.st.defines.license_speed_no_license as f64;
    assert!((licensed_equipment_production_speed(&w, CountryId(buyer), local_design) - inactive_speed).abs() < 1e-9);
    let canceled_output = named_output_ic(&mut w, buyer, line, local_design, 12);
    assert!(relation_output > canceled_output, "inactive named production cannot regain the active relation production bonus");
    assert_eq!(relation_license_modifier(&w, CountryId(buyer), seller, "license_production_speed"), Some(0.25));
}
