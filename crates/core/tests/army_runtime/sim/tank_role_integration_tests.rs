//! Native modular-tank role integration witnesses. These tests use the installed
//! equipment/technology/project catalogs; no test invents tank costs or combat stats.
use super::CountryId;
use super::DivisionKind;
use super::DivisionTemplate;
use super::EquipmentType;
use super::FULL;
use super::LicenseImportSnapshot;
use super::LicenseSource;
use super::TankClass;
use super::WarMode;
use super::World;
use super::equipment_inventory::EquipmentLots;
use crate::sim::equipment_conversion::equipment_conversion;
use crate::sim::equipment_conversion::set_equipment_conversion;
use aoww_core::sim::test_runtime::division_combat;
use aoww_core::testkit::scenarios::complete_special_project;
#[cfg(test)]
use aoww_core::testkit::scenarios::energy_report;
use std::collections::BTreeMap;

pub(super) fn native_role_fixture() -> Option<(World, &'static crate::game_data::GameData)> {
    let (w, data) = crate::testkit::real_world(WarMode::None)?;
    Some((w, data))
}

fn native_world() -> Option<(World, &'static crate::game_data::GameData, u16)> {
    let (w, data) = native_role_fixture()?;
    Some((w, data, data.tag("GER")?))
}

fn changes(slot: &str, module: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(slot.to_owned(), module.to_owned())])
}

fn create_design(w: &mut World, owner: u16, equipment: &str, name: &str, modules: &BTreeMap<String, String>) -> u32 {
    let (id, _) = crate::sim::equipment_designs::create_player_design_with_upgrades(
        w,
        CountryId(owner),
        equipment,
        name,
        None,
        modules,
        &BTreeMap::new(),
    )
    .unwrap_or_else(|error| panic!("could not create native design {name} ({equipment}): {error}"));
    let design = crate::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(owner), id).unwrap();
    assert!(design.ready && design.plan.complete, "{name} must be an actual complete player design");
    assert!(
        crate::sim::equipment_designs::design_technology_ready(w, aoww_types::CountryId(owner), design),
        "{name} must pass live technology gates"
    );
    id
}

fn set_all_tech(w: &mut World, owner: u16, researched: bool) {
    w.research.researched[owner as usize].fill(researched);
    aoww_core::testkit::scenarios::refresh_technology_effects(w, CountryId(owner));
}

fn assert_close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.002, "{a} != {b}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn native_medium_roles_fit_through_live_tech_gates_and_reach_issued_combat() {
    let Some((mut w, _data, owner)) = native_world() else {
        return;
    };
    let c = owner as usize;
    let aa = "medium_tank_aa_chassis_1";
    let amphib = "medium_tank_amphibious_chassis_1";
    let flame = "medium_tank_flame_chassis_1";
    for id in [aa, amphib, flame] {
        assert!(w.st.equipment.is_design_type(id), "{id} must be materialized as a numbered role model");
        assert_eq!(w.st.equipment.kind_of(id), Some(EquipmentType::Tanks), "{id} must enter the shared tank stock family");
    }
    assert_close(w.st.equipment.stats(aa).hardness, 0.65);
    assert_close(w.st.equipment.stats("medium_tank_chassis_1").hardness, 0.85);
    assert_close(w.st.equipment.stats(amphib).hardness, 0.7);

    // The native chassis and AA gun are independently technology-gated. Remove
    // only their exact unlockers to prove each live check rejects the locked case.
    let chassis_unlocks: Vec<_> =
        w.st.tech.techs.iter().enumerate().filter(|(_, t)| t.enables.iter().any(|x| x == aa)).map(|(i, _)| i).collect();
    let aa_unlocks: Vec<_> =
        w.st.tech
            .techs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.enables_modules.iter().any(|x| x == "tank_anti_air_cannon"))
            .map(|(i, _)| i)
            .collect();
    assert!(!chassis_unlocks.is_empty(), "native AA role must have an equipment unlock");
    assert!(!aa_unlocks.is_empty(), "native AA cannon must have a module unlock");
    let saved_research = w.research.researched[c].clone();
    for &index in &chassis_unlocks {
        w.research.researched[c][index] = false;
    }
    assert!(
        !crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), aa),
        "an unresearched native role stays unavailable"
    );
    for (index, &value) in saved_research.iter().enumerate() {
        w.research.researched[c][index] = value;
    }
    for &index in &aa_unlocks {
        w.research.researched[c][index] = false;
    }
    assert!(!w.st.tech.module_unlocked(&w.research.researched[c], "tank_anti_air_cannon"), "an unresearched AA module stays unavailable");
    for (index, &value) in saved_research.iter().enumerate() {
        w.research.researched[c][index] = value;
    }

    set_all_tech(&mut w, owner, true);
    w.experience.army_experience[c] = i32::MAX / 4;
    let unlocked_research = w.research.researched[c].clone();
    assert!(crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), aa));
    for &index in &aa_unlocks {
        w.research.researched[c][index] = false;
    }
    assert!(
        crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), aa),
        "AA chassis entitlement remains researched while its armament is locked"
    );
    assert!(!w.st.tech.module_unlocked(&w.research.researched[c], "tank_anti_air_cannon"));
    let rejected_aa_fit = crate::sim::equipment_designs::create_player_design_with_upgrades(
        &mut w,
        CountryId(owner),
        aa,
        "Locked native AA gun fit",
        None,
        &changes("main_armament_slot", "tank_anti_air_cannon"),
        &BTreeMap::new(),
    );
    assert!(
        rejected_aa_fit.as_ref().is_err_and(|error| error.to_string().contains("design awaits module technology")),
        "the live design entrypoint must reject an unavailable AA gun even when its role is unlocked"
    );
    for (index, &value) in unlocked_research.iter().enumerate() {
        w.research.researched[c][index] = value;
    }
    let base_unlocks: Vec<_> =
        w.st.tech
            .techs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.enables.iter().any(|x| x == "medium_tank_chassis_1"))
            .map(|(i, _)| i)
            .collect();
    assert!(!base_unlocks.is_empty(), "native medium chassis base unlock must exist");
    let amphib_module_unlocks: Vec<_> =
        w.st.tech
            .techs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.enables_modules.iter().any(|x| x == "amphibious_drive"))
            .map(|(i, _)| i)
            .collect();
    assert!(!amphib_module_unlocks.is_empty(), "native amphibious module unlock must exist");
    for &index in &base_unlocks {
        w.research.researched[c][index] = false;
    }
    assert!(
        !crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), amphib),
        "an unlocked amphibious role cannot borrow a different medium physical chassis level"
    );
    for (index, &value) in unlocked_research.iter().enumerate() {
        w.research.researched[c][index] = value;
    }
    for &index in &amphib_module_unlocks {
        w.research.researched[c][index] = false;
    }
    assert!(!w.st.tech.module_unlocked(&w.research.researched[c], "amphibious_drive"));
    assert!(
        !crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), amphib),
        "the native amphibious tech also explicitly grants the role, so removing that grant removes role eligibility"
    );
    for (index, &value) in unlocked_research.iter().enumerate() {
        w.research.researched[c][index] = value;
    }
    let source = create_design(
        &mut w,
        owner,
        "medium_tank_chassis_1",
        "Native role integration source",
        &changes("main_armament_slot", "tank_auto_cannon"),
    );
    let aa_id = create_design(&mut w, owner, aa, "Native role integration AA", &changes("main_armament_slot", "tank_anti_air_cannon"));
    let amphib_id = create_design(
        &mut w,
        owner,
        amphib,
        "Native role integration amphibious",
        &BTreeMap::from([
            ("main_armament_slot".to_owned(), "tank_auto_cannon".to_owned()),
            ("special_type_slot_1".to_owned(), "amphibious_drive".to_owned()),
        ]),
    );
    assert!(crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), amphib_id).unwrap().plan.complete);

    // The medium flame duplicate has no standalone enable_equipments entry.
    // Exercise the source-backed Italy project path instead of inventing one:
    // its output calls ITA_add_basic_light_flamethrower_template after the
    // native ITA_italian_tankettes focus has been completed.
    let (mut italy, data) = native_role_fixture().expect("native data fixture");
    let ita = data.tag("ITA").expect("native Italy tag");
    let ic = ita as usize;
    set_all_tech(&mut italy, ita, true);
    italy.experience.army_experience[ic] = i32::MAX / 4;
    let focus_tree = italy.focus.tree[ic].expect("Italy has its native tree");
    let focus_id = italy.st.focus.trees[focus_tree]
        .focuses
        .iter()
        .position(|f| f.id == "ITA_italian_tankettes")
        .expect("native Italy focus is present");
    italy.focus.done[ic].resize(italy.st.focus.trees[focus_tree].focuses.len(), false);
    italy.focus.done[ic][focus_id] = true;
    let flame_project =
        italy.st.special_projects.project("sp:sp_land_flamethrower_tank").expect("the native land flamethrower project must be installed");
    assert!(
        !crate::sim::special_projects::special_project_completed(&italy, ita, flame_project),
        "the 1936 Italy fixture begins before the native flame project"
    );
    let advanced_flame_tech = italy
        .st
        .tech
        .techs
        .iter()
        .position(|t| t.id == "sp_armored_advanced_flamethrower_tech")
        .expect("the special project creates its native hidden technology");
    let basic_flame_tech = italy
        .st
        .tech
        .techs
        .iter()
        .position(|t| t.id == "sp:sp_land_flamethrower_tank")
        .expect("the native project output creates its module-unlock technology");
    let module_unlocks: Vec<_> = italy
        .st
        .tech
        .techs
        .iter()
        .enumerate()
        .filter(|(_, tech)| tech.enables_modules.iter().any(|module| italy.st.equipment.module_allows_equipment_type(module, "flame")))
        .map(|(index, _)| index)
        .collect();
    for &index in &module_unlocks {
        italy.research.researched[ic][index] = false;
    }
    italy.research.researched[ic][basic_flame_tech] = false;
    italy.research.researched[ic][advanced_flame_tech] = false;
    aoww_core::testkit::scenarios::refresh_technology_effects(&mut italy, CountryId(ita));
    assert!(
        !italy.st.tech.module_unlocked(&italy.research.researched[ic], "flamethrower"),
        "basic flame module must begin locked before its project output"
    );
    assert!(!italy.research.researched[ic][advanced_flame_tech]);
    assert!(complete_special_project(&mut italy, ita, flame_project, None, true), "native project output should complete in this fixture");
    assert!(crate::sim::special_projects::special_project_completed(&italy, ita, flame_project));
    assert!(italy.research.researched[ic][basic_flame_tech]);
    assert!(!italy.research.researched[ic][advanced_flame_tech]);
    assert!(
        italy.st.tech.module_unlocked(&italy.research.researched[ic], "flamethrower"),
        "native project output must grant the basic flamethrower module"
    );
    let italy_medium_unlocks: Vec<_> = italy
        .st
        .tech
        .techs
        .iter()
        .enumerate()
        .filter(|(_, tech)| tech.enables.iter().any(|equipment| equipment == "medium_tank_chassis_1"))
        .map(|(index, _)| index)
        .collect();
    assert!(!italy_medium_unlocks.is_empty(), "the native physical medium chassis needs an explicit unlock");
    let flame_module_unlocks: Vec<_> = italy
        .st
        .tech
        .techs
        .iter()
        .enumerate()
        .filter(|(_, tech)| tech.enables_modules.iter().any(|module| italy.st.equipment.module_allows_equipment_type(module, "flame")))
        .map(|(index, _)| index)
        .collect();
    assert!(flame_module_unlocks.contains(&basic_flame_tech));
    let italy_research = italy.research.researched[ic].clone();
    for &index in &italy_medium_unlocks {
        italy.research.researched[ic][index] = false;
    }
    assert!(
        !crate::sim::equipment_designs::design_type_unlocked(&italy, aoww_types::CountryId(ita), flame),
        "the project module cannot unlock a flame duplicate without its exact physical chassis"
    );
    for (index, &value) in italy_research.iter().enumerate() {
        italy.research.researched[ic][index] = value;
    }
    for &index in &flame_module_unlocks {
        italy.research.researched[ic][index] = false;
    }
    assert!(
        !crate::sim::equipment_designs::design_type_unlocked(&italy, aoww_types::CountryId(ita), flame),
        "the flame duplicate must remain locked without a researched flame-allowed module grant"
    );
    for (index, &value) in italy_research.iter().enumerate() {
        italy.research.researched[ic][index] = value;
    }
    let medium_flame = create_design(&mut italy, ita, flame, "Native medium flame role", &changes("main_armament_slot", "flamethrower"));
    assert!(
        crate::sim::equipment_designs::equipment_design(&italy, aoww_types::CountryId(ita), medium_flame).unwrap().plan.complete,
        "the native project module grants the medium flame role against its exact researched source chassis"
    );
    let flame_design = italy.equipment.equipment_designs[ic]
        .iter()
        .find(|d| d.name == "L3 Lf" && d.plan.equipment == "light_tank_flame_chassis_1")
        .expect("native Italy's completed project must run its scripted flame role output");
    assert!(flame_design.plan.complete && flame_design.kind == Some(EquipmentType::Tanks));
    assert!(flame_design.plan.modules.values().any(|module| module == "flamethrower"));

    // The AA role's declared .65 hardness and native air_attack must flow from
    // the physical issued lot through division_combat, not the template cache.
    let unit = "medium_sp_anti_air_brigade";
    let code = DivisionTemplate::LINE_NAMES.iter().position(|&name| name == unit).unwrap() as u8;
    let mut layout = vec![0; DivisionTemplate::LINE_COLUMNS * DivisionTemplate::LINE_ROWS];
    layout[..4].fill(code);
    assert!(!w.st.unit_data.get(unit).unwrap().is_support);
    w.training_state.templates[c][2] = DivisionTemplate {
        id: 2,
        name: "Native AA role integration division".into(),
        kind: DivisionKind::Armor,
        tank_battalions: 4,
        tank_class: TankClass::Medium,
        line_layout: layout,
        ..Default::default()
    };
    assert!(w.training_state.templates[c][2].layout_valid(&w.st.unit_data));
    assert!(crate::sim::equipment_refit::model_fits(&w, &w.training_state.templates[c][2], aa_id, 3));
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, owner);
    let __cap = w.capital[c].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, DivisionKind::Armor, 2);
    let division = d.id;
    w.divisions.push(d);
    let cached = w.countries.template_combat[c][2].unwrap();
    let need = w.training_state.templates[c][2].equipment_costs_from(&w.st.unit_data)[3];
    assert_eq!(need, 160, "four native SP-AA battalions require forty AA chassis each");
    let mut lots = EquipmentLots::default();
    lots.0.insert(aa_id, need);
    crate::sim::equipment_inventory::assign_named_equipment(&mut w, division, FULL, lots);
    let issued = division_combat(&w, w.divisions.iter().find(|d| d.id == division).unwrap()).unwrap();
    assert_close(issued.profile.hardness, 0.65);
    assert!(
        crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), aa_id).unwrap().plan.combat_stats().air_attack
            > 0.0
    );
    assert!(issued.anti_air_attack > cached.anti_air_attack, "issued native AA hardware must change the actual division combat result");

    // Preserve a separate unequal-number boundary and the explicit unknown
    // real-upgrade price boundary while all plans remain native and complete.
    let newer = create_design(
        &mut w,
        owner,
        "medium_tank_aa_chassis_2",
        "Native role integration newer AA",
        &changes("main_armament_slot", "tank_anti_air_cannon"),
    );
    assert!(
        w.st.equipment
            .land_conversion_profile(
                &crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), source).unwrap().plan,
                &crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), newer).unwrap().plan,
                w.st.defines.land_conversion_ic_factor,
                w.st.defines.land_conversion_resource_min,
            )
            .is_err(),
        "a newer numbered physical chassis is not a conversion source match"
    );
    // Engine rule docs/equipment.md#conversion-upgrade-cost: a gained
    // upgrade level is priced on top of the module conversion.
    let quote = |plan: &crate::equipment::DesignPlan| {
        w.st.equipment
            .land_conversion_profile(
                &crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), source).unwrap().plan,
                plan,
                w.st.defines.land_conversion_ic_factor,
                w.st.defines.land_conversion_resource_min,
            )
            .unwrap()
            .0
    };
    let plain = crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), aa_id).unwrap().plan.clone();
    let mut upgraded = plain.clone();
    upgraded.upgrades.insert("tank_nsb_engine_upgrade".into(), 1);
    assert!(quote(&upgraded) > quote(&plain), "a gained upgrade level adds its per-level cost");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn native_aa_role_conversion_shares_exact_obsolete_and_captured_source_across_save_resume() {
    let Some((mut w, data, owner)) = native_world() else {
        return;
    };
    let c = owner as usize;
    set_all_tech(&mut w, owner, true);
    w.experience.army_experience[c] = i32::MAX / 4;
    let source = create_design(
        &mut w,
        owner,
        "medium_tank_chassis_1",
        "Tank role conversion physical source",
        &changes("main_armament_slot", "tank_auto_cannon"),
    );
    let target = create_design(
        &mut w,
        owner,
        "medium_tank_aa_chassis_1",
        "Tank role conversion AA target",
        &changes("main_armament_slot", "tank_anti_air_cannon"),
    );
    w.equipment.equipment_designs[c].iter_mut().find(|d| d.id == source).unwrap().obsolete = true;
    let source_plan = crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), source).unwrap().plan.clone();
    let target_plan = crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), target).unwrap().plan.clone();
    assert!(
        w.st.equipment
            .land_conversion_profile(
                &source_plan,
                &target_plan,
                w.st.defines.land_conversion_ic_factor,
                w.st.defines.land_conversion_resource_min,
            )
            .is_ok(),
        "the role alias and its base chassis resolve to one same-numbered physical source"
    );

    // Isolate only these new named models in the live conversion pools. Three
    // obsolete domestic and two captured examples share the one physical source.
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "medium_tank_chassis_1",
        "Tank role conversion physical source",
        3,
    )
    .unwrap();
    w.equipment.named_inventory.stock[c].1.insert((source, data.tag("SOV").unwrap()), 3);
    w.equipment.captured[c][3] += 2;
    w.equipment.named_inventory.captured[c].0.insert(source, 2);
    w.equipment.named_inventory.captured[c].1.insert((source, data.tag("SOV").unwrap()), 2);
    let aggregate_before = w.equipment.stockpiles[c][3] + w.equipment.captured[c][3];
    assert_eq!(crate::sim::equipment_conversion::conversion_source_pools(&w, CountryId(owner), source), (3, 2));

    // Excess off-map capacity ensures both lines can finish the bounded five
    // item source batch; costs and resources still come from the live profile.
    for lines in &mut w.production.production_lines {
        lines.clear();
    }
    // Make energy and resource availability explicit instead of relying on
    // the historical production setup or a stale shortage snapshot.
    w.state_grid.state_eff.fill(FULL);
    for resources in &mut w.resources.state_resources {
        resources.fill(1_000_000);
    }
    w.commerce.trade.res_production = crate::sim::trade::resource_production(&w);
    w.commerce.trade.res_shortage.fill([0.0; crate::sim::res::N]);
    w.buildings.offsite_buildings[c][1] = w.buildings.offsite_buildings[c][1].saturating_add(10_000);
    let first = crate::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), target, 10_000, 0.0, Some(3), true).unwrap();
    let second = crate::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), target, 10_000, 0.0, None, true).unwrap();
    for line in [first, second] {
        w.production.production_lines[c].iter_mut().find(|l| l.id == line).unwrap().efficiency = 1000;
        set_equipment_conversion(&mut w, CountryId(owner), line, Some(source)).unwrap();
    }
    for line in [first, second] {
        let conversion = equipment_conversion(&w, CountryId(owner), line).unwrap();
        let quote =
            crate::sim::equipment_conversion::equipment_conversion_preview(&w, CountryId(owner), line, Some(source)).unwrap().unwrap();
        assert_eq!((conversion.ic_cost, conversion.resources), quote, "the saved profile must use the existing engine conversion quote");
        let line_profile =
            crate::sim::equipment_designs::line_profile(&w, c, w.production.production_lines[c].iter().find(|l| l.id == line).unwrap());
        assert_eq!(line_profile.0, conversion.ic_cost);
        assert_eq!(line_profile.1, conversion.resources.map(|v| v.ceil() as i32));
        assert!(conversion.ic_cost > 0 && conversion.resources.iter().all(|v| v.is_finite() && *v >= 0.0));
    }
    let energy = energy_report(&w, c);
    assert!(energy.class_coverage[1] >= 0.999, "the bounded conversion run must have enough live coal-backed energy");
    assert_eq!(w.production.production_lines[c].len(), 2, "only the two explicit named-model conversion lines may produce this batch");
    aoww_core::testkit::scenarios::try_production(&mut w).expect("the installed 1936 production/energy state has valid daily inputs");
    let made_first = equipment_conversion(&w, CountryId(owner), first).unwrap().converted;
    let made_second = equipment_conversion(&w, CountryId(owner), second).unwrap().converted;
    assert_eq!((made_first, made_second), (3, 2), "the finite first order takes its exact share of the shared source");
    assert_eq!(w.equipment.named_inventory.stock[c].count(source), 0);
    assert_eq!(w.equipment.named_inventory.captured[c].count(source), 0);
    assert_eq!(w.equipment.named_inventory.stock[c].count(target), 5);
    assert_eq!(w.equipment.named_inventory.stock[c].1.get(&(target, data.tag("SOV").unwrap())), Some(&5));
    assert_eq!(
        w.equipment.stockpiles[c][3] + w.equipment.captured[c][3],
        aggregate_before,
        "conversion replaces pieces and transfers captured pieces into domestic stock"
    );
    assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    let blocked_progress = w.production.production_lines[c].iter().find(|l| l.id == second).unwrap().progress;
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    assert_eq!(
        equipment_conversion(&w, CountryId(owner), second).unwrap().converted,
        2,
        "an exhausted shared source does not generate extra target items"
    );
    assert_eq!(
        w.production.production_lines[c].iter().find(|l| l.id == second).unwrap().progress,
        blocked_progress,
        "source-less conversion waits without accumulating unusable IC"
    );

    // Header-based external save/load into a fresh same-data World; then both
    // paths receive one new physical source and must continue identically.
    let save_path = crate::testkit::TempSave::new("native-tank-role");
    crate::sim::save_state::save_to(&w, &save_path).unwrap();
    let mut resumed = crate::sim::new_world(w.st.map.clone(), data, WarMode::None, 1.0);
    crate::sim::save_state::load_from(&mut resumed, &save_path).unwrap();
    assert_eq!(
        crate::sim::world_day::checksum(&resumed),
        crate::sim::world_day::checksum(&w),
        "fresh World Header load must reconstruct the same role designs and conversion ledgers"
    );
    for state in [&mut w, &mut resumed] {
        crate::sim::equipment_inventory::change_named_stock(
            state,
            CountryId(owner),
            CountryId(owner),
            "medium_tank_chassis_1",
            "Tank role conversion physical source",
            1,
        )
        .unwrap();
        state.equipment.named_inventory.stock[c].1.insert((source, data.tag("SOV").unwrap()), 1);
        state.day += 1;
        aoww_core::testkit::scenarios::try_production(state).unwrap();
    }
    assert_eq!(
        crate::sim::world_day::checksum(&w),
        crate::sim::world_day::checksum(&resumed),
        "continuing production from a fresh load preserves the source/target count and origin ledgers"
    );
    assert_eq!(resumed.equipment.named_inventory.stock[c].count(target), 6);
    assert_eq!(resumed.equipment.named_inventory.stock[c].1.get(&(target, data.tag("SOV").unwrap())), Some(&6));
    assert!(crate::sim::equipment_inventory::named_inventory_valid(&resumed));

    // A named AA model can be imported through the real request/reply path.
    // This deliberately has the seller answer the request; it does not rely on
    // AI auto-acceptance or assert any native license-price formula.
    let buyer = data.tag("POL").unwrap();
    let third = data.tag("FRA").unwrap();
    let stock_before_license = resumed.equipment.stockpiles.clone();
    let captured_before_license = resumed.equipment.captured.clone();
    let named_stock_before_license = resumed.equipment.named_inventory.stock.clone();
    let named_captured_before_license = resumed.equipment.named_inventory.captured.clone();
    let access = crate::sim::licenses::license_versions::request_license_access(
        &mut resumed,
        aoww_types::CountryId(buyer),
        aoww_types::CountryId(owner),
    )
    .unwrap();
    crate::sim::licenses::license_versions::reply_license_access(&mut resumed, aoww_types::CountryId(owner), access, true).unwrap();
    let license_request = crate::sim::licenses::license_versions::request_named_production_license(
        &mut resumed,
        CountryId(buyer),
        CountryId(owner),
        LicenseSource::Equipment { design: target },
        1.0,
    )
    .unwrap();
    let source_epoch = resumed
        .commerce
        .equipment_market
        .production_licensing
        .requests
        .iter()
        .find(|request| request.id == license_request)
        .expect("native AA license request must retain its frozen source epoch")
        .source_epoch;
    assert_ne!(source_epoch, 0);
    let (license_id, imported) =
        crate::sim::license_imports::reply_named_production_license(&mut resumed, CountryId(owner), license_request, true)
            .unwrap()
            .expect("the explicit seller reply should import the native AA model");
    let source_design = crate::sim::equipment_designs::equipment_design(&resumed, aoww_types::CountryId(owner), target).unwrap();
    let source_plan = source_design.plan.clone();
    let source_kind = source_design.kind;
    let imported_design = crate::sim::equipment_designs::equipment_design(&resumed, aoww_types::CountryId(buyer), imported).unwrap();
    assert_eq!(imported_design.plan, source_plan);
    assert_eq!(imported_design.kind, source_kind);
    assert_eq!(imported_design.plan.modules, source_plan.modules);
    assert_close(imported_design.plan.combat_stats().hardness, 0.65);
    assert_close(source_plan.combat_stats().hardness, 0.65);
    let import_record = resumed
        .commerce
        .equipment_market
        .production_licensing
        .imports
        .iter()
        .find(|license| license.id == license_id)
        .expect("the imported model must retain its license identity");
    assert_eq!(import_record.source_epoch, source_epoch);
    assert_eq!(import_record.local_id, imported);
    assert!(matches!(
        &import_record.snapshot,
        LicenseImportSnapshot::Equipment { design, .. } if design.plan == source_plan
    ));
    assert_eq!(resumed.equipment.stockpiles, stock_before_license);
    assert_eq!(resumed.equipment.captured, captured_before_license);
    assert_eq!(resumed.equipment.named_inventory.stock, named_stock_before_license);
    assert_eq!(resumed.equipment.named_inventory.captured, named_captured_before_license);

    let onward_access = crate::sim::licenses::license_versions::request_license_access(
        &mut resumed,
        aoww_types::CountryId(third),
        aoww_types::CountryId(buyer),
    )
    .unwrap();
    crate::sim::licenses::license_versions::reply_license_access(&mut resumed, aoww_types::CountryId(buyer), onward_access, true).unwrap();
    let before_onward = crate::sim::world_day::checksum(&resumed);
    assert!(
        crate::sim::licenses::license_versions::request_named_production_license(
            &mut resumed,
            CountryId(third),
            CountryId(buyer),
            LicenseSource::Equipment { design: imported },
            1.0,
        )
        .is_err()
    );
    assert_eq!(
        crate::sim::world_day::checksum(&resumed),
        before_onward,
        "an imported AA model cannot be onward licensed, and the rejected request is atomic"
    );

    let license_path = crate::testkit::TempSave::new("native-tank-role-license");
    crate::sim::save_state::save_to(&resumed, &license_path).unwrap();
    let mut license_loaded = crate::sim::new_world(resumed.st.map.clone(), data, WarMode::None, 1.0);
    crate::sim::save_state::load_from(&mut license_loaded, &license_path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&license_loaded), crate::sim::world_day::checksum(&resumed));
    let restored_import = crate::sim::equipment_designs::equipment_design(&license_loaded, aoww_types::CountryId(buyer), imported).unwrap();
    assert_eq!(restored_import.plan, source_plan);
    assert_close(restored_import.plan.combat_stats().hardness, 0.65);
    assert_eq!(
        license_loaded
            .commerce
            .equipment_market
            .production_licensing
            .imports
            .iter()
            .find(|license| license.id == license_id)
            .unwrap()
            .source_epoch,
        source_epoch
    );
    assert_eq!(license_loaded.equipment.stockpiles, stock_before_license);
    assert_eq!(license_loaded.equipment.captured, captured_before_license);
    assert_eq!(license_loaded.equipment.named_inventory.stock, named_stock_before_license);
    assert_eq!(license_loaded.equipment.named_inventory.captured, named_captured_before_license);
}
