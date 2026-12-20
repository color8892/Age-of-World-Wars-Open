//! Candidate regressions: execution belongs to the root's centralized queue.
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NO_SLOT;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::acclimatization::template_gain;
use aoww_core::testkit::equipment::division_combat;
#[cfg(test)]
use aoww_core::testkit::scenarios::division_acclimatization_info;
use aoww_core::testkit::scenarios::needs_tick;
use aoww_core::testkit::scenarios::recover_org;
use aoww_core::testkit::scenarios::refresh_template_combat;
use aoww_core::testkit::scenarios::tick;
use aoww_core::testkit::scenarios::update_weather;
use aoww_core::testkit::steps::declare_war;
use std::sync::Arc;

fn hour(w: &World, d: &mut Division, weather: &[WeatherCondition], battle: bool, heat: f32) {
    hour_mode(w, d, weather, battle, heat, (0, 0), false);
}
fn hour_mode(w: &World, d: &mut Division, weather: &[WeatherCondition], battle: bool, heat: f32, dmg: (i32, i32), in_battle: bool) {
    let n = w.controller.len();
    let full = vec![1000u16; n];
    let supply = vec![1000i32; n];
    let zero = vec![0i32; n];
    let rail = vec![0u8; n];
    let inputs = aoww_sim_land::combat::battle::MoveInputs {
        st: &w.st,
        infra: &w.buildings.infra_eff,
        controller: &w.controller,
        supply: &supply,
        incoming: &zero,
        supply_ratio: &full,
        field: &[],
        orders: &[],
        rail: &rail,
        wars: &w.wars,
        weather,
        templates: &w.training_state.templates,
        passage: &[],
        province_speed: &[],
        paradrops: &[],
        zone_air_superiority: &[],
        penalties: &[],
    };
    let ability = aoww_tactics::land_combat::AbilityMarch { heat_attrition: heat, ..Default::default() };
    let owner = d.owner;
    aoww_core::testkit::scenarios::move_division(
        &inputs,
        d,
        aoww_sim_land::combat::battle::MoveUnit {
            climate_in_battle: battle,
            belligerent: owner.raw(),
            fuel_ratio: 1000,
            ability,
            dmg,
            in_battle,
            ..Default::default()
        },
    );
}
fn division(w: &World) -> Division {
    let mut d = *w.divisions.iter().find(|d| d.owner == w.controller[d.loc as usize]).unwrap();
    d.strength = FULL;
    d.org = 500;
    d.manual = true;
    d.next = NO_HOP;
    d.order = NO_HOP;
    d.order_slot = NO_SLOT;
    d.front = aoww_types::CountryId(NONE);
    d.supply_lack = 0;
    d.supply_grace_left = w.st.defines.supply_grace;
    d.acclimatization = [0.0; 2];
    d
}
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.00001, "{a} != {b}");
}

#[test]
fn climate_hourly_gain_battle_opposite_loss_neutral_decay_and_bounds() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    let mut cold = division(&w);
    let mut combat = cold;
    tick(&w.st, None, &mut cold, WeatherCondition::DeepSnow, false);
    tick(&w.st, None, &mut combat, WeatherCondition::DeepSnow, true);
    near(cold.acclimatization[0], 0.15 / 24.0);
    near(combat.acclimatization[0], cold.acclimatization[0] * 3.0);
    let original = cold.acclimatization[0];
    cold.acclimatization = [0.5, 0.5];
    tick(&w.st, None, &mut cold, WeatherCondition::DesertHeat, true);
    near(cold.acclimatization[0], 0.5 - original * 2.0);
    near(cold.acclimatization[1], 0.5 + original * 3.0);
    for weather in [WeatherCondition::Clear, WeatherCondition::Mud, WeatherCondition::MonsoonRain] {
        let before = cold.acclimatization;
        tick(&w.st, None, &mut cold, weather, false);
        near(cold.acclimatization[0], before[0] - original);
        near(cold.acclimatization[1], before[1] - original);
    }
    cold.acclimatization = [0.999, 0.001];
    tick(&w.st, None, &mut cold, WeatherCondition::DeepSnow, true);
    assert_eq!(cold.acclimatization, [1.0, 0.0]);
    assert!(!needs_tick(&cold, WeatherCondition::DeepSnow));
    assert!(needs_tick(&cold, WeatherCondition::Clear));
    cold.strength = 0;
    let frozen = cold.acclimatization;
    tick(&w.st, None, &mut cold, WeatherCondition::DesertHeat, false);
    assert_eq!(cold.acclimatization, frozen);
    assert!(!needs_tick(&cold, WeatherCondition::DesertHeat));
}

#[test]
fn zero_gain_preserves_legacy_weather_and_no_climate_bonus_is_created() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).acclimatization_speed_gain = 0.0;
    let mut d = division(&w);
    tick(&w.st, None, &mut d, WeatherCondition::DeepSnow, true);
    assert_eq!(d.acclimatization, [0.0; 2]);
    for weather in [WeatherCondition::DeepSnow, WeatherCondition::DesertHeat] {
        let old = recover_org(25, &d, weather, &w.st.defines, 0.0);
        assert_eq!(old, if weather == WeatherCondition::DeepSnow { 15 } else { 20 });
        d.acclimatization = [1.0; 2];
        assert_eq!(recover_org(25, &d, weather, &w.st.defines, 0.0), 25);
        d.acclimatization = [0.0; 2];
    }
}

#[test]
fn climate_custom_native_defines_drive_gain_combat_and_loss_without_hardcoded_rates() {
    let section = [
        ("ACCLIMATIZATION_SPEED_GAIN".into(), "0.24".into()),
        ("ACCLIMATIZATION_IN_COMBAT_SPEED_FACTOR".into(), "5".into()),
        ("ACCLIMATIZATION_LOSS_SPEED_FACTOR".into(), "4".into()),
    ]
    .into_iter()
    .collect();
    let sections = [("NMILITARY".into(), section)].into_iter().collect();
    let defs = aoww_core::defines::from_sections(&sections).unwrap();
    assert_eq!(defs.acclimatization_speed_gain, 0.24);
    assert_eq!(defs.acclimatization_in_combat_speed_factor, 5.0);
    assert_eq!(defs.acclimatization_loss_speed_factor, 4.0);
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut w.st).defines = Arc::new(defs);
    let mut d = division(&w);
    d.acclimatization = [0.0, 0.5];
    tick(&w.st, None, &mut d, WeatherCondition::DeepSnow, true);
    near(d.acclimatization[0], 0.05);
    near(d.acclimatization[1], 0.46);
}

#[test]
fn selected_line_battalion_gain_is_weighted_support_adds_and_unselected_sources_do_not_leak() {
    use aoww_core::units_data::SubUnit;
    use aoww_core::units_data::UnitData;
    let mut units = UnitData::default();
    let defaults = SubUnit::default();
    let infantry = SubUnit { acclimatization_cold_climate_gain_factor: Some(2.0), ..defaults };
    let defaults = SubUnit::default();
    let artillery = SubUnit { acclimatization_cold_climate_gain_factor: Some(0.0), ..defaults };
    let defaults = SubUnit::default();
    let support = SubUnit { is_support: true, acclimatization_cold_climate_gain_factor: Some(3.0), ..defaults };
    units.sub_units.insert("infantry".into(), infantry);
    units.sub_units.insert("artillery_brigade".into(), artillery);
    units.sub_units.insert("winter_logistics_support".into(), support);
    let defaults = DivisionTemplate::default();
    let mut t = DivisionTemplate { infantry_battalions: 3, artillery_battalions: 1, ..defaults };
    near(template_gain(&t, &units)[0], 1.5);
    t.set_extra_support_named("winter_logistics_support", true).unwrap();
    near(template_gain(&t, &units)[0], 4.5);
    units.sub_units.get_mut("winter_logistics_support").unwrap().acclimatization_cold_climate_gain_factor = Some(-20.0);
    assert_eq!(template_gain(&t, &units)[0], -1.0);
    units.sub_units.get_mut("winter_logistics_support").unwrap().acclimatization_cold_climate_gain_factor = Some(f32::NAN);
    near(template_gain(&t, &units)[0], 1.5);
}

#[test]
fn actual_hourly_recovery_consumes_both_climates_and_paid_heat_ability_once() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).acclimatization_speed_gain = 0.0;
    let seed = division(&w);
    let run = |weather, adaptation, ability| {
        let mut d = seed;
        d.acclimatization = adaptation;
        hour(&w, &mut d, &vec![weather; w.controller.len()], false, ability);
        assert_eq!(d.strength, seed.strength, "recovery does not create men/equipment");
        d.org - seed.org
    };
    let clear = run(WeatherCondition::Clear, [0.0; 2], 0.0);
    assert!(clear > 0);
    for (weather, axis) in [(WeatherCondition::DeepSnow, 0), (WeatherCondition::DesertHeat, 1)] {
        let low = run(weather, [0.0; 2], 0.0);
        let mut adapted = [0.0; 2];
        adapted[axis] = 1.0;
        assert!(low < clear);
        assert_eq!(run(weather, adapted, 0.0), clear);
        let mut wrong = [1.0; 2];
        wrong[axis] = 0.0;
        assert_eq!(run(weather, wrong, 0.0), low, "opposite adaptation gives no protection");
    }
    let heat = WeatherCondition::DesertHeat;
    assert_eq!(run(heat, [0.0; 2], -1.0), clear);
    assert_eq!(run(heat, [1.0; 2], -1.0), clear, "no double relief beyond clear recovery");
    let mut half = seed;
    half.acclimatization[1] = 0.5;
    assert_eq!(run(heat, [0.0, 0.5], 1.0), recover_org(clear, &half, heat, &w.st.defines, 1.0));
}

#[test]
fn actual_combat_hour_preserves_damage_then_adaptation_improves_postcombat_readiness() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).acclimatization_speed_gain = 0.0;
    for weather in [WeatherCondition::DeepSnow, WeatherCondition::DesertHeat] {
        let mut raw = division(&w);
        let mut adapted = raw;
        adapted.acclimatization = [1.0; 2];
        let initial_org = raw.org;
        let initial_strength = raw.strength;
        let wx = vec![weather; w.controller.len()];
        hour_mode(&w, &mut raw, &wx, true, 0.0, (100, 10), true);
        hour_mode(&w, &mut adapted, &wx, true, 0.0, (100, 10), true);
        assert_eq!(raw.org, initial_org - 100);
        assert_eq!(raw.org, adapted.org);
        assert_eq!(raw.strength, initial_strength - 10);
        assert_eq!(raw.strength, adapted.strength);
        hour(&w, &mut raw, &wx, false, 0.0);
        hour(&w, &mut adapted, &wx, false, 0.0);
        assert!(adapted.org > raw.org, "actual postcombat readiness uses adaptation");
        assert_eq!(raw.strength, adapted.strength, "no recovery creates casualty replacements");
    }
}

#[test]
fn actual_snow_march_uses_adaptation_for_speed_and_per_crossing_strength_conservation() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).acclimatization_speed_gain = 0.0;
    let mut seed = division(&w);
    seed.org = FULL;
    let next = *w.st.map.neighbors(seed.loc as usize).iter().find(|&&p| w.controller[p as usize] == seed.owner).unwrap();
    seed.next = next;
    seed.progress_m = 0;
    let snow = vec![WeatherCondition::DeepSnow; w.controller.len()];
    let mut raw = seed;
    let mut adapted = seed;
    adapted.acclimatization[0] = 1.0;
    hour(&w, &mut raw, &snow, false, 0.0);
    hour(&w, &mut adapted, &snow, false, 0.0);
    assert_eq!(raw.loc, seed.loc);
    assert_eq!(adapted.loc, seed.loc);
    assert!(adapted.progress_m > raw.progress_m);
    assert_eq!(raw.strength, FULL);
    assert_eq!(adapted.strength, FULL);
    raw.progress_m = aoww_sim_land::combat::side::edge_length(&w.st, seed.loc, next) - 1;
    adapted.progress_m = raw.progress_m;
    hour(&w, &mut raw, &snow, false, 0.0);
    hour(&w, &mut adapted, &snow, false, 0.0);
    assert_eq!(raw.loc, next);
    assert_eq!(adapted.loc, next);
    assert_eq!(adapted.strength, FULL);
    assert_eq!(raw.strength, FULL - w.st.defines.march_attrition_deep_snow);
    assert_eq!(raw.org, adapted.org, "adaptation does not remove normal marching org cost");
}

#[test]
fn movement_switches_exposure_to_real_destination_next_hour() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    let mut d = division(&w);
    d.org = FULL;
    let origin = d.loc;
    let next = *w.st.map.neighbors(origin as usize).iter().find(|&&p| w.controller[p as usize] == d.owner).unwrap();
    let mut weather = vec![WeatherCondition::Clear; w.controller.len()];
    weather[origin as usize] = WeatherCondition::DeepSnow;
    weather[next as usize] = WeatherCondition::DesertHeat;
    d.next = next;
    d.progress_m = aoww_sim_land::combat::side::edge_length(&w.st, origin, next) - 1;
    hour(&w, &mut d, &weather, false, 0.0);
    assert_eq!(d.loc, next);
    assert!(d.acclimatization[0] > 0.0);
    assert_eq!(d.acclimatization[1], 0.0);
    hour(&w, &mut d, &weather, false, 0.0);
    assert_eq!(d.acclimatization[0], 0.0);
    assert!(d.acclimatization[1] > 0.0);
}

fn roundtrip(w: &World) -> World {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "aoww-climate-{}-{}.save",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    aoww_core::sim::save_state::save_to(w, &path).expect("valid current-format source including Header");
    let bytes = std::fs::read(&path).unwrap();
    let mut loaded = w.clone();
    for d in &mut loaded.divisions {
        d.acclimatization = [0.0; 2];
    }
    aoww_core::sim::save_state::load_from(&mut loaded, &path).expect("current reader includes Header and climate state");
    aoww_core::sim::save_state::save_to(&loaded, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(w), aoww_core::sim::world_day::checksum(&loaded));
    loaded
}

#[test]
fn climate_current_header_roundtrip_idle_producer_and_saved_continuation_one_eight_workers() {
    let (mut seed, _) = aoww_core::testkit::world(WarMode::None);
    let map = Arc::make_mut(&mut Arc::make_mut(&mut seed.st).map);
    for (_, y) in &mut map.centroid {
        *y = 0.0;
    }
    for d in &mut seed.divisions {
        d.manual = true;
        d.next = NO_HOP;
        d.order = NO_HOP;
        d.front = aoww_types::CountryId(NONE);
        d.org = FULL;
        d.acclimatization = [0.0, 0.125];
    }
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let id = seed.divisions[0].id;
    let mut a = seed.clone();
    let mut b = roundtrip(&seed);
    for _ in 0..2 {
        one.install(|| aoww_core::sim::world_day::step_day(&mut a));
        eight.install(|| aoww_core::sim::world_day::step_day(&mut b));
        assert_eq!(aoww_core::sim::world_day::checksum(&a), aoww_core::sim::world_day::checksum(&b));
        assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
        b = roundtrip(&b);
    }
    let info = division_acclimatization_info(&a, id).unwrap();
    assert_eq!(info.weather, WeatherCondition::DeepSnow);
    assert!(info.progress[0] > 0.0, "fully organized idle garrison still adapts");
    assert_eq!(info.progress[1], 0.0);
    assert!(division_acclimatization_info(&a, u32::MAX).is_none());
}

#[test]
fn climate_invalid_persistent_progress_is_rejected_by_current_writer() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    for invalid in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
        let mut bad = w.clone();
        bad.divisions[0].acclimatization[0] = invalid;
        let path = std::env::temp_dir().join(format!("aoww-climate-invalid-{}.save", std::process::id()));
        assert!(aoww_core::sim::save_state::save_to(&bad, &path).is_err());
        if path.exists() {
            std::fs::remove_file(path).unwrap();
        }
    }
    let mut valid = w.clone();
    valid.divisions[0].acclimatization = [0.1234567, 0.7654321];
    let path = std::env::temp_dir().join(format!("aoww-climate-invalid-reader-{}.save", std::process::id()));
    aoww_core::sim::save_state::save_to(&valid, &path).unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let mut needle = 0.1234567f32.to_le_bytes().to_vec();
    needle.extend_from_slice(&0.7654321f32.to_le_bytes());
    let positions: Vec<_> = bytes.windows(needle.len()).enumerate().filter_map(|(i, b)| (b == needle.as_slice()).then_some(i)).collect();
    assert_eq!(positions.len(), 1, "unique physical division climate payload");
    bytes[positions[0]..positions[0] + 4].copy_from_slice(&f32::NAN.to_le_bytes());
    std::fs::write(&path, aoww_core::testkit::scenarios::reseal(bytes)).unwrap();
    let mut loaded = w.clone();
    assert!(
        aoww_core::sim::save_state::load_from(&mut loaded, &path).is_err(),
        "complete Header current reader rejects nonfinite climate state"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
#[cfg(feature = "real-data-tests")]
fn native_selected_winter_logistics_and_jungle_pioneers_accelerate_actual_divisions() {
    let dir = aoww_core::testkit::game_dir().expect("native climate test requires installed game data");
    let units = aoww_core::units_data::load(&dir.join("common/units"));
    let defines = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(defines.acclimatization_speed_gain, 0.15);
    assert_eq!(defines.acclimatization_in_combat_speed_factor, 3.0);
    assert_eq!(defines.acclimatization_loss_speed_factor, 2.0);
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut w.st).unit_data = Arc::new(units);
    Arc::make_mut(&mut w.st).defines = Arc::new(defines);
    let d = division(&w);
    let plain = DivisionTemplate::standard_infantry();
    for (name, weather, axis) in
        [("winter_logistics_support", WeatherCondition::DeepSnow, 0), ("jungle_pioneers_support", WeatherCondition::DesertHeat, 1)]
    {
        let mut selected = plain.clone();
        selected.set_extra_support_named(name, true).unwrap();
        assert_eq!(template_gain(&plain, &w.st.unit_data), [0.0; 2]);
        near(template_gain(&selected, &w.st.unit_data)[axis], 3.0);
        w.training_state.templates[d.owner.index()][d.template_id as usize] = plain.clone();
        let mut baseline = d;
        hour(&w, &mut baseline, &vec![weather; w.controller.len()], false, 0.0);
        w.training_state.templates[d.owner.index()][d.template_id as usize] = selected;
        let mut boosted = d;
        hour(&w, &mut boosted, &vec![weather; w.controller.len()], false, 0.0);
        near(boosted.acclimatization[axis], baseline.acclimatization[axis] * 4.0);
        assert_eq!(boosted.acclimatization[1 - axis], 0.0);
        let mut fighting = d;
        hour(&w, &mut fighting, &vec![weather; w.controller.len()], true, 0.0);
        near(fighting.acclimatization[axis], boosted.acclimatization[axis] * 3.0);
        assert_eq!(boosted.strength, baseline.strength);
    }
}

/// Deliberately synthetic zero-firepower training equipment, loaded by the
/// existing production fixture, not a patched damage formula or combat buffer.
/// Its live researched model has zero attack stats. One infantry battalion
/// gives positive organisation/HP and a known width, so a genuine battle can
/// retain a frontline despite producing exactly zero damage.
fn zero_firepower_climate_battle() -> (World, [u32; 5]) {
    let (_, models) = aoww_core::testkit::production_world(WarMode::None);
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "FRA"], 2, 2);
    data.equipment = models.equipment;
    data.tech = models.tech;
    for history in &mut data.history {
        history.technologies = vec!["fixture_production_model".into()];
    }
    data.unit_data.sub_units.insert(
        "infantry".into(),
        aoww_core::units_data::SubUnit {
            name: "infantry".into(),
            max_strength: 25.0,
            max_organisation: 60.0,
            combat_width: 2.0,
            default_morale: 0.3,
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    let mut map = aoww_core::testkit::grid_map(12, 6, 0);
    for (_, y) in &mut map.centroid {
        *y = 0.0;
    }
    let mut w = aoww_core::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    // These tests are about combat and climate; the winter attrition rule is switched off here.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).winter_attrition_level = 0.0;
    w.training_state.recruit_manual.fill(true);
    w.research.tech_manual.fill(true);
    w.training_state.training.iter_mut().for_each(Vec::clear);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    let template = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
    w.training_state.templates = vec![vec![template]; 3];
    refresh_template_combat(&mut w);
    {
        let st = Arc::make_mut(&mut w.st);
        st.prov_width.fill((2, 0));
        let defs = Arc::make_mut(&mut st.defines);
        // A continuing front's waiting reserves cannot enter by a later roll.
        defs.reinforce_chance = 0.0;
        defs.speed_reinforcement_bonus = 0.0;
        defs.army_initiative_reinforce_factor = 0.0;
    }
    let (origin, target) = w
        .controller
        .iter()
        .enumerate()
        .find_map(|(p, &c)| {
            (c == 1).then(|| w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == 0).map(|&q| (q, p as u32))).flatten()
        })
        .expect("real adjacent hostile battlefield on the synthetic map");
    let idle = w
        .controller
        .iter()
        .enumerate()
        .find(|&(p, &c)| c == 0 && p as u32 != origin && w.st.map.neighbors(p).iter().all(|&q| w.controller[q as usize] == 0))
        .unwrap()
        .0 as u32;
    let neutral = w.controller.iter().position(|&c| c == 2).unwrap() as u32;
    let mut ids = [0; 5];
    // Stable insertion order selects attacker before same-width waiting reserve.
    for (slot, owner, loc) in [(0, 0, origin), (1, 1, target), (2, 0, origin), (3, 0, idle), (4, 2, neutral)] {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), loc, DivisionKind::Infantry, 0);
        d.org = FULL;
        d.strength = FULL;
        d.manual = true;
        d.next = NO_HOP;
        d.order = NO_HOP;
        d.front = aoww_types::CountryId(NONE);
        d.supply_lack = 0;
        d.supply_grace_left = w.st.defines.supply_grace;
        ids[slot] = d.id;
        w.divisions.push(d);
    }
    declare_war(&mut w, CountryId(0), CountryId(1));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::Move { owner: CountryId(0), divisions: vec![ids[0], ids[2]], target })],
    );
    aoww_core::testkit::steps::rebuild_front(&mut w);
    update_weather(&mut w);
    w.supply.fill(1000);
    w.logistics.supply_ratio.fill(1000);
    w.combat.incoming.fill(0);
    for &id in &ids {
        let d = w.divisions.iter().find(|d| d.id == id).unwrap();
        let actual = division_combat(&w, d).expect("real selected template and researched equipment derive combat");
        assert_eq!((actual.profile.soft_attack, actual.profile.hard_attack), (0.0, 0.0));
        assert_eq!(actual.profile.width, 2.0);
        assert_eq!(w.state_grid.weather[d.loc as usize], WeatherCondition::DeepSnow);
    }
    assert!(!w.wars.at_war(0, 2) && !w.wars.at_war(1, 2));
    assert!(
        w.divisions
            .iter()
            .filter(|d| [ids[0], ids[2]].contains(&d.id))
            .all(|d| d.order == target && d.order_slot != NO_SLOT && d.next == NO_HOP)
    );
    assert_eq!(w.divisions.iter().find(|d| d.id == ids[3]).unwrap().org, FULL);
    (w, ids)
}

fn assert_zero_damage_climate_front(w: &World, ids: [u32; 5], hours: u32) {
    for (slot, id) in ids.into_iter().enumerate() {
        let d = w.divisions.iter().find(|d| d.id == id).expect("all real deployed fixture divisions survive");
        let multiplier = if slot < 2 { 3.0 } else { 1.0 };
        near(d.acclimatization[0], hours as f32 * w.st.defines.acclimatization_speed_gain / 24.0 * multiplier);
        assert_eq!(d.acclimatization[1], 0.0);
        assert_eq!((d.org, d.strength), (FULL, FULL), "zero-firepower combat has no rounded or whole casualties");
        assert_eq!(
            w.army_command.front_line.binary_search(&id).is_ok(),
            slot < 2,
            "only naturally admitted actual combatants receive the fought_at front identity"
        );
    }
}

#[test]
fn actual_world_zero_damage_front_uses_fought_ledger_and_idle_reserve_neutral_do_not_get_combat_gain() {
    let (seed, ids) = zero_firepower_climate_battle();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut a = seed.clone();
    let mut b = seed;
    for hour in 0..3 {
        let batch = |w: &mut World| {
            let ledger = aoww_core::testkit::scenarios::land_batch(w, hour, 1);
            assert!(ledger.manpower.iter().all(|&loss| loss == 0));
            assert!(ledger.carry.values().all(|&damage| damage == (0, 0)), "no subpoint damage silently marks combat");
        };
        one.install(|| batch(&mut a));
        eight.install(|| batch(&mut b));
        assert_zero_damage_climate_front(&a, ids, hour + 1);
        assert_zero_damage_climate_front(&b, ids, hour + 1);
        assert_eq!(aoww_core::sim::world_day::checksum(&a), aoww_core::sim::world_day::checksum(&b));
        assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
        if hour == 0 {
            b = roundtrip(&b);
        }
    }
}

#[test]
fn actual_daily_zero_damage_climate_battle_saved_continuation_matches_one_eight_workers() {
    let (seed, ids) = zero_firepower_climate_battle();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut a = seed.clone();
    let mut b = seed;
    for day in 0..2 {
        one.install(|| aoww_core::sim::world_day::step_day(&mut a));
        eight.install(|| aoww_core::sim::world_day::step_day(&mut b));
        assert_zero_damage_climate_front(&a, ids, (day + 1) * 24);
        assert_zero_damage_climate_front(&b, ids, (day + 1) * 24);
        assert_eq!(aoww_core::sim::world_day::checksum(&a), aoww_core::sim::world_day::checksum(&b));
        assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
        if day == 0 {
            b = roundtrip(&b);
        }
    }
}
