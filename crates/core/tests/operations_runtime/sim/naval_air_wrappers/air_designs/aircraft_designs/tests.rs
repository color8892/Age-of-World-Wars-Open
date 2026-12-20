//! The aircraft designer in the world: eligibility from the world's technologies, DLC and air
//! experience, committing a model, producing it, and saving it (real vanilla data).
use crate::save::Bin;
use crate::sim::CountryId;
use crate::sim::WarMode;
use crate::sim::equipment_designs::set_production_design;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::World;
#[cfg(test)]
use aoww_core::testkit::scenarios::aircraft_preview;
use aoww_world::state::design_template_bonuses;
use std::collections::BTreeMap;

const AIRFRAME: &str = "small_plane_airframe_1";

fn gun() -> BTreeMap<String, String> {
    BTreeMap::from([("fixed_main_weapon_slot".to_owned(), "light_mg_2x".to_owned())])
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final collective acceptance")]
fn aircraft_country_xp_discount_preview_affordability_and_actual_debit_agree() {
    let Some((mut w, owner)) = germany() else {
        return;
    };
    let base = aircraft_preview(&w, CountryId(owner), AIRFRAME, &gun()).unwrap().xp_cost_hundredths.unwrap();
    w.countries.country_mods[owner as usize].equipment_upgrade_xp_cost = -0.2;
    w.countries.country_mods[owner as usize].air_equipment_upgrade_xp_cost = -0.2;
    let fee = (base as f64 * 0.6).round() as i32;
    assert_eq!(aircraft_preview(&w, CountryId(owner), AIRFRAME, &gun()).unwrap().xp_cost_hundredths, Some(fee as i64));
    w.air.experience[owner as usize] = fee;
    let (_, paid) =
        crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(owner), AIRFRAME, "Country discount actual plane", &gun())
            .unwrap();
    assert_eq!(paid, fee);
    assert_eq!(w.air.experience[owner as usize], 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final collective acceptance")]
fn aircraft_finite_design_discount_preview_failed_submit_and_actual_gate_agree() {
    let Some((mut w, owner)) = germany() else {
        return;
    };
    let raw = aircraft_preview(&w, CountryId(owner), AIRFRAME, &gun()).unwrap().xp_cost_hundredths.unwrap();
    w.countries.country_mods[owner as usize].equipment_upgrade_xp_cost = -0.2;
    w.countries.country_mods[owner as usize].air_equipment_upgrade_xp_cost = -0.2;
    w.countries.design_template_bonuses = vec![
        design_template_bonuses::DesignTemplateBonus {
            id: 1,
            country: owner,
            name: "weaker".into(),
            equipment: vec![AIRFRAME.into()],
            uses: 2,
            cost_factor: 0.2,
        },
        design_template_bonuses::DesignTemplateBonus {
            id: 2,
            country: owner,
            name: "stronger".into(),
            equipment: vec![AIRFRAME.into()],
            uses: 2,
            cost_factor: 0.5,
        },
    ];
    w.countries.next_design_template_bonus_id = 3;
    let fee = ((raw as f64 * 0.6).round() * 0.5).round() as i32;
    let before = w.countries.design_template_bonuses.clone();
    assert_eq!(aircraft_preview(&w, CountryId(owner), AIRFRAME, &gun()).unwrap().xp_cost_hundredths, Some(fee as i64));
    assert_eq!(w.countries.design_template_bonuses, before, "preview cannot consume a use");
    w.air.experience[owner as usize] = fee - 1;
    assert!(crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(owner), AIRFRAME, "unfunded", &gun()).is_err());
    assert_eq!(w.countries.design_template_bonuses, before);
    w.air.experience[owner as usize] = fee;
    let (_, paid) =
        crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(owner), AIRFRAME, "exact discounted budget", &gun())
            .unwrap();
    assert_eq!((paid, w.air.experience[owner as usize]), (fee, 0));
    assert_eq!(w.countries.design_template_bonuses[0].uses, 2);
    assert_eq!(w.countries.design_template_bonuses[1].uses, 1, "successful actual design consumes only the strongest grant");
}

/// Germany with the technologies the small airframe and its gun need, and air experience.
fn germany() -> Option<(World, u16)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    for (i, t) in w.st.tech.techs.iter().enumerate() {
        if t.enables.iter().any(|e| e == AIRFRAME)
            || t.enables_modules.iter().any(|m| m == "light_mg_2x" || m == "engine_1" || m == "engines_1")
        {
            w.research.researched[c][i] = true;
        }
    }
    w.air.experience[c] = 5_000;
    Some((w, ger))
}

fn current_bytes(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(w, &mut b);
    b.written().map_err(String::from)
}

fn write_file(w: &mut World, name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("aoww-aircraft-{name}-{}.aoww", std::process::id()));
    crate::save::write(&path, current_bytes(w).unwrap()).unwrap();
    path
}

#[test]
fn a_world_without_the_catalog_refuses_every_design() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    assert!(crate::sim::aircraft_designs::aircraft_catalog(&w).is_none());
    assert!(crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), AIRFRAME, "X", &gun()).is_err());
    assert!(aircraft_preview(&w, CountryId(0), AIRFRAME, &gun()).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_preview_names_what_blocks_a_design_and_changes_nothing() {
    let Some((mut w, ger)) = germany() else { return };
    w.air.experience[ger as usize] = 0;
    let before = crate::sim::world_day::checksum(&w);
    let p = aircraft_preview(&w, CountryId(ger), AIRFRAME, &BTreeMap::new()).unwrap();
    let codes: Vec<&str> = p.blockers().map(|d| d.code).collect();
    assert!(codes.contains(&"structure_invalid") && codes.contains(&"insufficient_xp"), "{codes:?}");
    let p = aircraft_preview(&w, CountryId(ger), AIRFRAME, &gun()).unwrap();
    let codes: Vec<&str> = p.blockers().map(|d| d.code).collect();
    assert_eq!(codes, ["insufficient_xp"], "the gun fills the structure; only experience is missing");
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    // A technology that is not researched blocks too.
    w.air.experience[ger as usize] = 5_000;
    for done in w.research.researched[ger as usize].iter_mut() {
        *done = false;
    }
    let p = aircraft_preview(&w, CountryId(ger), AIRFRAME, &gun()).unwrap();
    assert!(p.blockers().any(|d| d.code == "airframe_tech_locked"));
    assert!(crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(ger), AIRFRAME, "Locked", &gun()).is_err());
    assert!(w.equipment.equipment_designs[ger as usize].iter().all(|d| d.name != "Locked"));
    assert_eq!(w.air.experience[ger as usize], 5_000, "a refusal costs nothing");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_committed_model_costs_experience_enters_production_and_saves() {
    let Some((mut w, ger)) = germany() else { return };
    let c = ger as usize;
    let p = aircraft_preview(&w, CountryId(ger), AIRFRAME, &gun()).unwrap();
    assert!(p.committable, "{:?}", p.blockers().collect::<Vec<_>>());
    let (id, xp) = crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(ger), AIRFRAME, "Bf 109 test", &gun()).unwrap();
    assert_eq!(xp as i64, p.xp_cost_hundredths.unwrap());
    assert_eq!(w.air.experience[c], 5_000 - xp);
    let design = crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(ger), id).unwrap();
    assert_eq!((design.kind, design.ready, design.plan.complete), (Some(EquipmentType::Fighter), true, true));
    assert_eq!(design.plan.ic_cost, p.production_cost_ic_hundredths.unwrap());
    assert_eq!(design.plan.modules.get("fixed_main_weapon_slot").map(String::as_str), Some("light_mg_2x"));
    // The same name twice is refused, at no cost.
    let xp_now = w.air.experience[c];
    assert!(crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(ger), AIRFRAME, "Bf 109 test", &gun()).is_err());
    assert_eq!(w.air.experience[c], xp_now);
    // Production takes the model: a line is set to it and costs what the design says.
    let line = w.production.production_lines[c]
        .iter()
        .find(|l| l.equipment_type == EquipmentType::Fighter)
        .map(|l| l.id)
        .or_else(|| crate::sim::equipment_designs::add_design_production(&mut w, CountryId(ger), id, 1, 0.0, None, true).ok());
    let line = line.expect("a fighter line");
    set_production_design(&mut w, CountryId(ger), line, id).unwrap();
    let l = w.production.production_lines[c].iter().find(|l| l.id == line).unwrap();
    assert_eq!((l.design_id, l.equipment_type), (id, EquipmentType::Fighter));
    assert_eq!(crate::sim::equipment_designs::line_profile(&w, c, l).0, design_cost(&w, ger, id));
    // It saves and loads back the same, the production line included.
    let path = write_file(&mut w, "design");
    let (mut loaded, _) = crate::testkit::real_world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        loaded.equipment.equipment_designs[c].last().map(|d| (d.id, d.name.clone(), d.plan.clone())),
        w.equipment.equipment_designs[c].last().map(|d| (d.id, d.name.clone(), d.plan.clone()))
    );
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}

fn design_cost(w: &World, owner: u16, id: u32) -> i64 {
    crate::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(owner), id).unwrap().plan.ic_cost
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_saved_model_that_no_longer_matches_the_catalog_is_refused() {
    let Some((mut w, ger)) = germany() else { return };
    let (id, _) = crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(ger), AIRFRAME, "Bf 109 test", &gun()).unwrap();
    // Corrupt a model created through the current designer, with its complete
    // frozen service profile, after the world passes its write-time checks.
    let valid = current_bytes(&mut w).unwrap();
    let original = crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(ger), id).unwrap().clone();
    let mut fragment = Bin::writer();
    fragment.item(&mut original.clone());
    let fragment = fragment.written().unwrap();
    let positions: Vec<_> =
        valid.windows(fragment.len()).enumerate().filter_map(|(at, bytes)| (bytes == fragment.as_slice()).then_some(at)).collect();
    assert_eq!(positions.len(), 1, "the complete design fragment identifies exactly one record");
    let at = positions[0];
    let path = write_file(&mut w, "current-valid-catalog-model");
    let (mut control, _) = crate::testkit::real_world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut control, &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        crate::sim::world_day::checksum(&control),
        crate::sim::world_day::checksum(&w),
        "the unmodified current model remains valid"
    );
    for case in 0..3 {
        let mut broken = w.clone();
        let d = broken.equipment.equipment_designs[ger as usize].iter_mut().find(|d| d.id == id).unwrap();
        match case {
            0 => d.plan.ic_cost += 1,
            1 => {
                d.plan.modules.insert("fixed_main_weapon_slot".into(), "no_such_module".into());
            }
            _ => d.plan.stats.insert("air_attack".into(), 99.0).map_or((), drop),
        }
        let bad = d.clone();
        let write_error = current_bytes(&mut broken).unwrap_err();
        assert_eq!(write_error, "invalid aircraft design mission profiles", "writer refuses case {case}");
        let mut replacement = Bin::writer();
        replacement.item(&mut bad.clone());
        let replacement = replacement.written().unwrap();
        let mut corrupted = valid.clone();
        drop(corrupted.splice(at..at + fragment.len(), replacement));
        let path = crate::testkit::TempSave::new("aircraft-broken");
        std::fs::write(&path, aoww_core::testkit::scenarios::seal(corrupted)).unwrap();
        let (mut loaded, _) = crate::testkit::real_world(WarMode::None).unwrap();
        let checksum = crate::sim::world_day::checksum(&loaded);
        let before = current_bytes(&mut loaded).unwrap();
        let error = crate::sim::save_state::load_from(&mut loaded, &path).unwrap_err();
        assert_eq!(error.to_string(), "invalid aircraft design mission profiles", "case {case}: {error}");
        assert_eq!(crate::sim::world_day::checksum(&loaded), checksum, "reader rejection is atomic for case {case}");
        assert_eq!(current_bytes(&mut loaded).unwrap(), before, "reader preserves all original bytes for case {case}");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_main_weapon_sets_production_identity_and_auxiliary_bombs_enable_cas() {
    let Some((w, _)) = germany() else { return };
    let none = BTreeMap::new();
    assert_eq!(crate::sim::aircraft_designs::aircraft_kind(&w, AIRFRAME, &none), None, "required main weapon is empty");
    assert_eq!(crate::sim::aircraft_designs::aircraft_kind(&w, AIRFRAME, &gun()), Some(EquipmentType::Fighter));
    let mut multirole = gun();
    multirole.insert("fixed_auxiliary_weapon_slot_1".into(), "bomb_locks".into());
    multirole.insert("engine_type_slot".into(), "engine_2_1x".into());
    assert_eq!(crate::sim::aircraft_designs::aircraft_kind(&w, AIRFRAME, &multirole), Some(EquipmentType::Fighter));
    multirole.insert("fixed_main_weapon_slot".into(), "bomb_locks".into());
    assert_eq!(crate::sim::aircraft_designs::aircraft_kind(&w, AIRFRAME, &multirole), Some(EquipmentType::Cas));
    assert_eq!(crate::sim::aircraft_designs::aircraft_kind(&w, "no_such_airframe", &none), None);
}
