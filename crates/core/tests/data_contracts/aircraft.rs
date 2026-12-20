use aoww_core::aircraft_data::{AirStats, AircraftData};
use aoww_core::sim::AirWingType;
use aoww_core::tech::TechData;

/// Technologies from a temporary game folder: (id, body) pairs.
fn tech_with(name: &str, techs: &[(&str, &str)]) -> (TechData, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("aoww_{}_aircraft_tech_{name}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(root.join("common/technologies")).unwrap();
    let body: String = techs
        .iter()
        .map(|(id, b)| {
            format!(
                "{id} = {{ {b} }}
"
            )
        })
        .collect();
    std::fs::write(
        root.join("common/technologies/t.txt"),
        format!(
            "technologies = {{
{body}}}"
        ),
    )
    .unwrap();
    (aoww_core::tech::load(&root).unwrap(), root)
}

fn done(t: &TechData, ids: &[&str]) -> Vec<bool> {
    let mut r = vec![false; t.techs.len()];
    for id in ids {
        r[t.index(id).unwrap() as usize] = true;
    }
    r
}

fn dir(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("aoww_{}_aircraft_{name}", std::process::id()));
    std::fs::remove_dir_all(&d).ok();
    std::fs::create_dir_all(d.join("modules")).unwrap();
    for (f, body) in files {
        std::fs::write(d.join(f), body).unwrap();
    }
    d
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_data_reads_the_installed_games_fixed_and_modular_models() {
    let Some(game) = aoww_core::testkit::game_dir() else { return };
    let data = AircraftData::load(&game.join("common/units/equipment"));
    let techs = aoww_core::tech::load(&game).unwrap();
    let none = vec![false; techs.techs.len()];
    let all = vec![true; techs.techs.len()];
    let model = |r: &[bool], role| data.representative_model(&techs, r, role).unwrap();
    // Everything researched: a sound newest model for every role.
    for role in [AirWingType::Fighter, AirWingType::CAS, AirWingType::StrategicBomber] {
        let (name, s) = model(&all, role);
        assert!(s.defence > 0.0 && s.agility > 0.0 && s.speed > 0.0, "{name}: {s:?}");
        // A CAS plane carries bombs and rockets, which add no air attack (see `role_categories`).
        assert_eq!(s.attack > 0.0, role != AirWingType::CAS || !name.contains("cas_airframe"), "{name}: {s:?}");
    }
    // Nothing researched: the oldest generation (the fixed model 0 ties the modular one by year; name order).
    assert_eq!(model(&none, AirWingType::Fighter).0, "fighter_equipment_0");
    // Fixed 1936 fighter (data: attack 18, defence 10, agility 50, speed 500).
    let mut r = done(&techs, &["early_fighter", "fighter1"]);
    let (name, s) = model(&r, AirWingType::Fighter);
    assert_eq!(name, "fighter_equipment_1");
    assert_eq!(s, AirStats { attack: 18.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32, defence: 10.0, agility: 50.0, speed: 500.0 });
    r[techs.index("CAS1").unwrap() as usize] = true;
    let (name, s) = model(&r, AirWingType::CAS);
    assert_eq!((name.as_str(), s.attack, s.defence), ("CAS_equipment_1", 6.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32, 14.0));
    r[techs.index("strategic_bomber1").unwrap() as usize] = true;
    assert_eq!(
        model(&r, AirWingType::StrategicBomber).1,
        AirStats { attack: 50.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32, defence: 25.0, agility: 5.0, speed: 400.0 }
    );
    // The By Blood Alone start of Germany: modular small and large airframes.
    let bba = done(&techs, &["iw_small_airframe", "basic_small_airframe", "iw_large_airframe", "aa_lmg", "engines_1", "engines_2"]);
    let (name, s) = model(&bba, AirWingType::Fighter);
    assert_eq!(name, "small_plane_airframe_1");
    assert!(s.attack > 0.0, "a weapon is fitted: {s:?}");
    assert_eq!(s.defence, 9.0, "airframe_1 defence, no module adds any");
    assert_eq!(model(&bba, AirWingType::CAS).0, "small_plane_cas_airframe_1");
    assert_eq!(model(&bba, AirWingType::StrategicBomber).0, "large_plane_airframe_0");
    assert!(data.issues.lock().unwrap().is_empty(), "{:?}", data.issues.lock().unwrap());
}

#[test]
fn aircraft_data_modular_airframe_fits_modules_in_the_documented_order() {
    let d = dir(
        "modular",
        &[
            (
                "planes.txt",
                r#"equipments = {
                af = { is_archetype = yes type = fighter air_defence = 4 air_agility = 30 maximum_speed = 400
                    module_slots = { fixed_main_weapon_slot = { allowed_module_categories = { fighter_weapon } }
                                     engine_type_slot = { allowed_module_categories = { plane_engine_type } } }
                    default_modules = { fixed_main_weapon_slot = empty engine_type_slot = eng1 } }
                af_0 = { archetype = af year = 1933 }
                af_1 = { archetype = af parent = af_0 year = 1936 air_defence = 9 module_slots = inherit }
            }"#,
            ),
            (
                "modules/m.txt",
                r#"equipment_modules = {
                limit = { has_dlc = "x" }
                eng1 = { category = plane_engine_type add_stats = { thrust = 10 } }
                eng2 = { category = plane_engine_type parent = eng1 add_stats = { thrust = 20 } multiply_stats = { maximum_speed = 0.2 } }
                gun1 = { category = fighter_weapon add_stats = { air_attack = 5 air_agility = -2 } }
                gun2 = { category = fighter_weapon parent = gun1 add_stats = { air_attack = 12 } }
                gun3 = { category = fighter_weapon add_stats = { air_attack = 30 } }
            }"#,
            ),
        ],
    );
    let data = AircraftData::load(&d);
    let (tech, root) = tech_with(
        "modular",
        &[
            ("af1", "enable_equipments = { af_1 }"),
            ("g2", "enable_equipment_modules = { gun2 }"),
            ("g3", "enable_equipment_modules = { gun3 }"),
            ("e2", "enable_equipment_modules = { eng2 }"),
        ],
    );
    let model = |ids: &[&str]| data.representative_model(&tech, &done(&tech, ids), AirWingType::Fighter).unwrap();
    // gun2 and gun3 need their techs, so the ungated gun1 (attack 5, agility -2) is fitted; eng1 adds no stat here.
    let (name, s) = model(&["af1"]);
    assert_eq!(name, "af_1");
    assert_eq!(s, AirStats { attack: 5.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32, defence: 9.0, agility: 28.0, speed: 400.0 });
    // gun3 scores highest; eng2 multiplies speed by 1.2 after the adds.
    let (_, s) = model(&["af1", "g2", "g3", "e2"]);
    assert_eq!((s.attack, s.defence, s.agility), (30.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32, 9.0, 30.0));
    assert!((s.speed - 480.0).abs() < 0.01, "400 * (1 + 0.2): {}", s.speed);
    // gun2 alone: its attack (12) replaces gun1's, and it inherits gun1's agility malus (child over parent).
    let (_, s) = model(&["af1", "g2"]);
    assert_eq!(s, AirStats { attack: 12.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32, defence: 9.0, agility: 28.0, speed: 400.0 });
    // A role without models gets neutral stats, not an invented number.
    assert_eq!(data.representative(&tech, &done(&tech, &["af1"]), AirWingType::StrategicBomber), AirStats::NEUTRAL);
    std::fs::remove_dir_all(&d).ok();
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn aircraft_data_cycles_and_unknown_modules_are_rejected_not_followed() {
    let d = dir(
        "cycles",
        &[
            (
                "planes.txt",
                r#"equipments = {
                p_a = { parent = p_b type = fighter year = 1936 air_attack = 3 }
                p_b = { parent = p_a type = fighter year = 1936 air_defence = 3 }
                ok = { type = fighter year = 1930 air_attack = 7 air_defence = 2 air_agility = 2 maximum_speed = 100
                       default_modules = { s = ghost } module_slots = { s = { allowed_module_categories = { x } } } }
            }"#,
            ),
            ("modules/m.txt", "equipment_modules = { mc1 = { parent = mc2 category = c } mc2 = { parent = mc1 category = c } }"),
        ],
    );
    let data = AircraftData::load(&d);
    let (tech, root) = tech_with("cycles", &[("t", "enable_equipments = { p_a p_b ok }")]);
    // The cyclic models (newer by year) are skipped; the sound older one is used, its missing default module ignored.
    let (name, s) = data.representative_model(&tech, &done(&tech, &["t"]), AirWingType::Fighter).unwrap();
    assert_eq!(name, "ok");
    assert_eq!(s, AirStats { attack: 7.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32, defence: 2.0, agility: 2.0, speed: 100.0 });
    assert!(!data.has_resolved_module("mc1"), "a module cycle is refused");
    let issues = data.issues.lock().unwrap().clone();
    assert!(issues.iter().any(|i| i.contains("inheritance cycle")), "{issues:?}");
    assert!(issues.iter().any(|i| i.contains("module inheritance cycle")), "{issues:?}");
    assert!(issues.iter().any(|i| i.contains("unknown module ghost")), "{issues:?}");
    std::fs::remove_dir_all(&d).ok();
    std::fs::remove_dir_all(&root).ok();
}
