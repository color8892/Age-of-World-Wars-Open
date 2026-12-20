use crate::sim::DivProfile;
use crate::sim::DivisionKind;
use crate::sim::FULL;
use crate::sim::World;
use crate::sim::equipment_inventory::EquipmentLots;
use crate::sim::experience_multiplier;
use aoww_core::sim::test_runtime::division_combat;
use aoww_core::testkit::combat_fixture::{issue, setup};
use aoww_core::testkit::steps::declare_war;
use aoww_sim_land::combat;
use aoww_types::CountryId;
use std::collections::HashMap;

fn profile(w: &World, id: u32) -> DivProfile {
    division_combat(w, w.divisions.iter().find(|d| d.id == id).unwrap()).unwrap().profile
}
fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.002, "{a} != {b}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn land_aa_uses_actual_issued_models_and_preserves_named_bonus() {
    let Some((mut w, owner, model, id)) = setup() else {
        return;
    };
    w.equipment.equipment_designs[owner as usize].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("air_attack".into(), 40.0);
    issue(&mut w, CountryId(owner), model, id, 1);
    let aa = |world: &World| division_combat(world, world.divisions.iter().find(|d| d.id == id).unwrap()).unwrap().anti_air_attack;
    close(aa(&w), 40.0);
    issue(&mut w, CountryId(owner), model, id, 4);
    close(aa(&w), 160.0);
    w.equipment.equipment_designs[owner as usize]
        .iter_mut()
        .find(|d| d.id == model)
        .unwrap()
        .mio_equipment_bonus
        .insert("air_attack".into(), 0.5);
    close(aa(&w), 240.0);
    assert_eq!(w.st.equipment.stats("light_tank_chassis_1").anti_air_attack, 0.0, "land AA never mutates the naval AA channel");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_combat_issued_models_weight_only_the_receiving_division() {
    let Some((mut w, owner, model, id)) = setup() else {
        return;
    };
    let plain = profile(&w, id);
    let __cap = w.capital[owner as usize].raw();
    let sibling = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, DivisionKind::Armor, 2);
    let other = sibling.id;
    w.divisions.push(sibling);
    crate::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(owner),
        CountryId(owner),
        "light_tank_chassis_1",
        "Combat test tank",
        1000,
    )
    .unwrap();
    assert_eq!(plain, profile(&w, id), "merely having a design or stock changes no division");
    issue(&mut w, CountryId(owner), model, id, 4);
    let full = profile(&w, id);
    assert_ne!(plain.armor, full.armor);
    let stats = crate::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.combat_stats();
    close(full.armor, stats.armor);
    close(full.piercing, stats.ap_attack);
    close(full.hardness, stats.hardness);
    assert_eq!(profile(&w, other), plain);
    for fraction in [1, 2, 3] {
        issue(&mut w, CountryId(owner), model, id, fraction);
        let mixed = profile(&w, id);
        let share = fraction as f32 / 4.0;
        for (a, b, c) in [
            (mixed.soft_attack, plain.soft_attack, full.soft_attack),
            (mixed.hard_attack, plain.hard_attack, full.hard_attack),
            (mixed.armor, plain.armor, full.armor),
            (mixed.piercing, plain.piercing, full.piercing),
            (mixed.breakthrough, plain.breakthrough, full.breakthrough),
        ] {
            close(a, b * (1.0 - share) + c * share);
        }
        assert_eq!(mixed.org, plain.org);
        assert_eq!(mixed.supply, plain.supply);
    }
    issue(&mut w, CountryId(owner), model, id, 8);
    assert_eq!(profile(&w, id), full, "excess allocations cannot multiply stats after a template edit");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_combat_losses_keep_composition_and_generic_reinforcement_dilutes_it() {
    let Some((mut w, owner, model, id)) = setup() else {
        return;
    };
    issue(&mut w, CountryId(owner), model, id, 4);
    let full = profile(&w, id);
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL / 2;
    assert_eq!(profile(&w, id), full, "strength damage is applied by battle, not twice in profile");
    crate::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    assert_eq!(profile(&w, id), full);
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL;
    crate::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, EquipmentLots::default());
    let mixed = profile(&w, id);
    w.equipment.named_inventory.divisions.remove(&id);
    let plain = profile(&w, id);
    close(mixed.armor, (full.armor + plain.armor) / 2.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_combat_physical_models_do_not_upgrade_with_research_or_change_creator() {
    let Some((mut w, owner, model, id)) = setup() else {
        return;
    };
    issue(&mut w, CountryId(owner), model, id, 4);
    let issued = profile(&w, id);
    w.research.researched[owner as usize].fill(true);
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, owner);
    assert_eq!(issued, profile(&w, id));
    w.equipment.named_inventory.divisions.remove(&id);
    assert_ne!(issued, profile(&w, id), "anonymous equipment still follows research");
    let foreign = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    w.training_state.templates[foreign as usize][2] = w.training_state.templates[owner as usize][2].clone();
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, foreign);
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().owner = aoww_types::CountryId(foreign);
    issue(&mut w, CountryId(foreign), model, id, 4);
    let foreign_profile = profile(&w, id);
    close(foreign_profile.armor, issued.armor);
    close(foreign_profile.piercing, issued.piercing);
    close(foreign_profile.soft_attack, issued.soft_attack);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_combat_battle_uses_model_armor_to_deflect_damage_and_model_attacks() {
    let Some((mut w, owner, model, id)) = setup() else {
        return;
    };
    let plain = profile(&w, id);
    issue(&mut w, CountryId(owner), model, id, 4);
    let custom = profile(&w, id);
    let index = w.divisions.iter().position(|d| d.id == id).unwrap();
    let damage = |piercing: f32| {
        let (mut org, mut strength) = (vec![0; w.divisions.len()], vec![0; w.divisions.len()]);
        let named = aoww_core::sim::test_runtime::named_division_combat(&w);
        let bt = combat::BattleView {
            peace_credit: None,
            intel_credit: None,
            targeted_combat: &[],
            extras: Default::default(),
            active_ciphers: &[],
            paradrops: &[],
            day: 0,
            landings: &[],
            hour: 0,
            divisions: &w.divisions,
            div_start: &[],
            div_list: &[],
            tc: &w.countries.template_combat,
            named_combat: &named,
            orders: &[],
            dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut org),
            dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut strength),
            reserve: None,
        };
        let mut side = combat::Side::new(&bt, &w.st.defines, &[(index, 1.0, 1.0)], 100.0, &[], &HashMap::new());
        side.aim(0.0);
        close(side.attacks, custom.soft_attack);
        close(side.armor, custom.armor);
        close(side.piercing, custom.piercing);
        assert_ne!(side.attacks, plain.soft_attack);
        side.take(&bt, &w.st.defines, &combat::Side { attacks: 200.0, piercing, ..Default::default() }, false, 1.0);
        (org[index], strength[index])
    };
    let deflected = damage(custom.armor - 0.01);
    let pierced = damage(custom.armor + 0.01);
    assert!(deflected.0 < pierced.0 && deflected.1 < pierced.1);
    let named = aoww_core::sim::test_runtime::named_division_combat(&w);
    let d = w.divisions[index];
    let tc = division_combat(&w, &d).unwrap();
    assert_eq!(combat::div_power(&w.countries.template_combat, &named, &d, &w.st.defines), {
        let exp = experience_multiplier(d.exp, &w.st.defines.unit_exp_levels, w.st.defines.experience_combat_factor);
        ((d.power(tc.attack as i32) as f32 * exp).round() as i32, (d.power(tc.defense as i32) as f32 * exp).round() as i32)
    });
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_combat_save_roundtrip_rebuilds_profiles_without_schema_change() {
    let Some((mut w, owner, model, id)) = setup() else {
        return;
    };
    issue(&mut w, CountryId(owner), model, id, 2);
    let before = profile(&w, id);
    let path = std::env::temp_dir().join(format!("aoww-combat-model-{}.aoww", std::process::id()));
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _, _) = setup().unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(before, profile(&loaded, id));
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&loaded));
    if let Some(artifact) = std::env::var_os("AOWW_TEST_COMBAT_SAVE") {
        crate::sim::save_state::save_to(&loaded, std::path::Path::new(&artifact)).unwrap();
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_combat_parallel_hourly_battle_is_deterministic_with_models() {
    let Some((mut one, owner, model, id)) = setup() else {
        return;
    };
    issue(&mut one, CountryId(owner), model, id, 4);
    let (mut eight, _, second_model, second_id) = setup().unwrap();
    assert_eq!(id, second_id);
    issue(&mut eight, CountryId(owner), second_model, second_id, 4);
    for w in [&mut one, &mut eight] {
        let enemy = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
        declare_war(w, CountryId(owner), CountryId(enemy));
        let (at, to) = w
            .controller
            .iter()
            .enumerate()
            .filter(|&(_, &c)| c == owner)
            .find_map(|(p, _)| {
                w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == enemy && w.st.land[q as usize]).map(|&q| (p as u32, q))
            })
            .unwrap();
        let attacker = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
        attacker.loc = at;
        attacker.next = to;
        attacker.manual = true;
        attacker.org = FULL;
        let defender = aoww_core::testkit::equipment::new_division(w, CountryId(enemy), to, DivisionKind::Infantry, 0);
        w.divisions.push(defender);
        aoww_core::testkit::steps::rebuild_front(w);
    }
    assert_eq!(crate::sim::world_day::checksum(&one), crate::sim::world_day::checksum(&eight));
    for (threads, w) in [(1, &mut one), (8, &mut eight)] {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| aoww_core::testkit::steps::hours(w));
    }
    assert_eq!(crate::sim::world_day::checksum(&one), crate::sim::world_day::checksum(&eight));
    assert!(one.divisions.iter().find(|d| d.id == id).unwrap().strength < FULL, "exercise actual combat, not idle divisions");
}
