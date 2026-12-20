//! Deferred fractional HP, weighted allocation, hard immunity and continuation checks.
use aoww_core::save::Bin;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::steps::bombing_levels;
use aoww_core::testkit::steps::state_bombing_runtime;
use aoww_core::testkit::steps::strategic_bombing_budget;
use aoww_core::testkit::steps::strategic_bombing_outcome;
use aoww_sim_naval_air::bombing_budget::{BombingDamage, BombingOutcome};
use std::sync::Arc;
fn world() -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    let defs = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs;
    for k in BuildingKind::ALL.into_iter().chain([BuildingKind::AntiAir, BuildingKind::Radar]) {
        defs.insert(
            k.vanilla_id().into(),
            aoww_core::buildings::BuildingDef {
                name: k.vanilla_id().into(),
                damage_factor: BuildingDamageFactor::Explicit(0.0),
                ..Default::default()
            },
        );
    }
    defs.get_mut("arms_factory").unwrap().damage_factor = BuildingDamageFactor::Explicit(1.0);
    defs.get_mut("arms_factory").unwrap().value = 8.0;
    w.buildings.state_mil[0] = 2;
    w
}
#[test]
fn bombing_budget_value_times_working_levels_weights_immunity_and_exhaustion() {
    let mut w = world();
    w.buildings.state_mil[0] = 1;
    w.buildings.state_civ[0] = 1;
    let defs = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs;
    let civ = defs.get_mut("industrial_complex").unwrap();
    civ.value = 5.0;
    civ.damage_factor = BuildingDamageFactor::Explicit(1.0);
    strategic_bombing_budget(&mut w, 0, 13.0, 24.0);
    let find = |kind| w.air.bombing_runtime.fractions.iter().find(|r| r.kind == kind).unwrap().hp_micro;
    assert_eq!(find(BuildingKind::MilitaryFactory), 16_000_000);
    assert_eq!(find(BuildingKind::CivilFactory), 10_000_000);
    assert!(w.air.bombing_runtime.fractions.iter().all(|r| matches!(r.kind, BuildingKind::MilitaryFactory | BuildingKind::CivilFactory)));
    strategic_bombing_budget(&mut w, 0, 1e20, 24.0);
    assert_eq!((w.buildings.state_mil[0], w.buildings.state_civ[0]), (0, 0));
    assert!(w.air.bombing_runtime.fractions.is_empty());
    assert_eq!(strategic_bombing_budget(&mut w, 0, 100.0, 24.0), 0.0);
}

#[test]
fn bombing_budget_state_scale_changes_actual_hp_allocation_without_changing_payload() {
    let mut w = world();
    w.buildings.state_mil[0] = 1;
    let province = w.st.states[0].provinces[0];
    w.buildings.land_forts[province as usize] = 1;
    let defs = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs;
    defs.get_mut("arms_factory").unwrap().value = 1.0;
    let fort = defs.get_mut("bunker").unwrap();
    fort.value = 1.0;
    fort.damage_factor = BuildingDamageFactor::Explicit(1.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).bombing.state_building_scale = 3.0;
    assert_eq!(strategic_bombing_budget(&mut w, 0, 20.0, 24.0), 40.0);
    let hp = |kind| w.air.bombing_runtime.fractions.iter().find(|r| r.kind == kind).unwrap().hp_micro;
    assert_eq!(hp(BuildingKind::MilitaryFactory), 30_000_000);
    assert_eq!(hp(BuildingKind::LandFort), 10_000_000);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).bombing.state_building_scale = 0.0;
    strategic_bombing_budget(&mut w, 0, 20.0, 24.0);
    assert_eq!(w.air.bombing_runtime.fractions.iter().find(|r| r.kind == BuildingKind::MilitaryFactory).unwrap().hp_micro, 30_000_000);
    assert_eq!(w.air.bombing_runtime.fractions.iter().find(|r| r.kind == BuildingKind::LandFort).unwrap().hp_micro, 50_000_000);
}

#[test]
fn end_of_day_building_loss_retires_only_the_exhausted_fraction_before_save() {
    let mut w = world();
    w.wars.declare(0, 1);
    w.state_owner[0] = aoww_types::CountryId(1);
    let capital = w.st.states[0].capital as usize;
    assert_eq!(w.controller[capital], 0);
    aoww_core::testkit::set_state_scorched(&mut w, 0, true);
    w.buildings.state_mil[0] = 1;
    w.buildings.state_civ[0] = 2;
    let rows = &mut w.air.bombing_runtime.fractions;
    for kind in [BuildingKind::MilitaryFactory, BuildingKind::CivilFactory] {
        rows.push(BombingDamage { state: 0, kind, hp_micro: 40_672_222, ..Default::default() });
    }
    rows.sort_by_key(BombingDamage::key);
    let mut before = Bin::writer();
    state_bombing_runtime(&mut w, &mut before);
    assert!(before.written().is_ok());
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!((w.buildings.state_mil[0], w.buildings.state_civ[0]), (0, 1));
    let mut after = Bin::writer();
    state_bombing_runtime(&mut w, &mut after);
    assert!(after.written().is_ok());
    let rows = &w.air.bombing_runtime.fractions;
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].kind, rows[0].hp_micro), (BuildingKind::CivilFactory, 40_672_222));
}

#[test]
fn bombing_budget_fractional_save_rejects_a_province_from_another_state() {
    let mut w = world();
    let province = w.st.states[1].provinces[0];
    w.buildings.land_forts[province as usize] = 1;
    w.air.bombing_runtime.fractions.push(BombingDamage {
        state: 0,
        province,
        kind: BuildingKind::LandFort,
        hp_micro: 1,
        ..Default::default()
    });
    assert_eq!(bombing_levels(&w, &w.air.bombing_runtime.fractions[0]), 0);
    let mut bin = Bin::writer();
    state_bombing_runtime(&mut w, &mut bin);
    assert!(bin.written().is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed strategic bombing coefficients")]
fn bombing_budget_real_data_native_state_building_scale() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let r = &w.st.defines.bombing;
    assert_eq!((r.damage, r.state_priority, r.province_priority, r.state_building_scale), (2.0, 1.5, 1.5, 1.0));
}

#[test]
fn bombing_outcome_receipts_count_only_actual_post_factor_hp_and_exhaustion() {
    let mut w = world();
    w.buildings.state_mil[0] = 2;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.get_mut("arms_factory").unwrap().damage_factor =
        BuildingDamageFactor::Explicit(0.25);
    let first = strategic_bombing_outcome(&mut w, 0, 15.0, 8.0);
    assert_eq!(first, BombingOutcome { budget: 10.0, actual_damage: 2.5 });
    assert_eq!(w.air.bombing_runtime.fractions[0].hp_micro, 2_500_000);
    assert_eq!(w.buildings.state_mil[0], 2);
    let last = strategic_bombing_outcome(&mut w, 0, 1e20, 24.0);
    assert_eq!(last.actual_damage, 197.5, "discarded overflow cannot become applied damage");
    assert_eq!(first.actual_damage + last.actual_damage, 200.0, "two actual levels have exactly 200 engine HP");
    assert_eq!(w.buildings.state_mil[0], 0);
    assert!(w.air.bombing_runtime.fractions.is_empty());
    assert_eq!(strategic_bombing_outcome(&mut w, 0, 1e20, 24.0), BombingOutcome::default());
}

#[test]
fn bombing_outcome_mixed_factors_immunity_and_micro_quantization_have_exact_receipts() {
    let mut w = world();
    w.buildings.state_mil[0] = 1;
    w.buildings.state_civ[0] = 1;
    let defs = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs;
    defs.get_mut("arms_factory").unwrap().damage_factor = BuildingDamageFactor::Explicit(0.5);
    let civ = defs.get_mut("industrial_complex").unwrap();
    civ.value = 5.0;
    civ.damage_factor = BuildingDamageFactor::Explicit(2.0);
    // Same 8:5 weighting, with .5 and 2 applied once after target allocation.
    assert_eq!(strategic_bombing_outcome(&mut w, 0, 13.0, 24.0), BombingOutcome { budget: 26.0, actual_damage: 28.0 });
    assert_eq!(w.air.bombing_runtime.fractions.iter().find(|r| r.kind == BuildingKind::MilitaryFactory).unwrap().hp_micro, 8_000_000);
    assert_eq!(w.air.bombing_runtime.fractions.iter().find(|r| r.kind == BuildingKind::CivilFactory).unwrap().hp_micro, 20_000_000);
    let mut adapter = w.clone();
    let expected = strategic_bombing_outcome(&mut w, 0, 13.0, 24.0);
    assert_eq!(strategic_bombing_budget(&mut adapter, 0, 13.0, 24.0), expected.budget);
    assert_eq!(aoww_core::testkit::world_bytes(&adapter), aoww_core::testkit::world_bytes(&w));
    let mut immune = world();
    Arc::make_mut(&mut Arc::make_mut(&mut immune.st).buildings).defs.get_mut("arms_factory").unwrap().damage_factor =
        BuildingDamageFactor::Explicit(0.0);
    assert_eq!(strategic_bombing_outcome(&mut immune, 0, 100.0, 24.0), BombingOutcome::default());
    let mut tiny = world();
    assert_eq!(strategic_bombing_outcome(&mut tiny, 0, 0.0000001, 24.0), BombingOutcome { budget: 0.0000002, actual_damage: 0.0 });
    assert!(tiny.air.bombing_runtime.fractions.is_empty(), "receipt preserves existing micro floor, without permanent sub-micro credit");
}

#[test]
fn bombing_outcome_full_world_save_continues_fractional_damage_without_refunding_budget() {
    let mut w = world();
    let first = strategic_bombing_outcome(&mut w, 0, 15.0, 8.0);
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut restored = w.clone();
    restored.air.bombing_runtime = Default::default();
    aoww_core::testkit::decode_world(&mut restored, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    let mut total = first.actual_damage;
    for _ in 0..30 {
        let a = strategic_bombing_outcome(&mut w, 0, 15.0, 8.0);
        let b = strategic_bombing_outcome(&mut restored, 0, 15.0, 8.0);
        assert_eq!(a, b);
        total += a.actual_damage;
    }
    assert_eq!(total, 200.0);
    assert_eq!(w.buildings.state_mil[0], 0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed bombing coefficient and building multiplier")]
fn native_bombing_outcome_uses_loaded_damage_and_airbase_factor_with_exact_final_hp() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let source = aoww_core::pdx::read_text(&root.join("common/defines/00_defines.lua")).unwrap();
    let native_damage = source
        .lines()
        .filter_map(|line| line.split("--").next()?.split_once('='))
        .find_map(|(key, value)| {
            (key.trim() == "AIR_WING_BOMB_DAMAGE_FACTOR").then(|| value.trim().trim_end_matches(',').parse::<f64>().unwrap())
        })
        .expect("native strategic bombing damage define REQUIRED");
    assert_eq!(native_damage, 2.0);
    let buildings = aoww_core::buildings::load(&root.join("common/buildings")).unwrap();
    assert_eq!(buildings.defs["air_base"].damage_factor, BuildingDamageFactor::Explicit(0.5));
    let mut w = world();
    w.buildings.state_mil[0] = 0;
    w.buildings.state_air_base[0] = 1;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).bombing.damage = native_damage;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.insert("air_base".into(), buildings.defs["air_base"].clone());
    let first = strategic_bombing_outcome(&mut w, 0, 15.0, 8.0);
    assert_eq!(first, BombingOutcome { budget: 10.0, actual_damage: 5.0 });
    assert_eq!(w.air.bombing_runtime.fractions[0].hp_micro, 5_000_000);
    let final_hit = strategic_bombing_outcome(&mut w, 0, 1e20, 24.0);
    assert_eq!(final_hit.actual_damage, 95.0);
    assert_eq!(w.buildings.state_air_base[0], 0);
    assert_eq!(first.actual_damage + final_hit.actual_damage, 100.0);
    assert_eq!(strategic_bombing_outcome(&mut w, 0, 1e20, 24.0), BombingOutcome::default());
    // Exact applied HP under the existing 100-HP engine convention; native
    // coefficients are verified separately from that user-selected convention.
}

use aoww_core::{buildings::BuildingDamageFactor, country_ai::BuildingKind};
