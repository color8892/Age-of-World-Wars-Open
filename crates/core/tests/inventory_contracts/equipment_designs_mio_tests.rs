//! MIO design bindings: immutable variants, their XP accounting, callbacks and v136 persistence.
use aoww_core::sim::CountryId;
use aoww_core::sim::equipment_designs::activate_equipment_designs;
use aoww_core::sim::equipment_designs::equipment_designs_valid;
use aoww_core::sim::mio::mio_production_for_design;
use aoww_core::sim::{DivisionKind, DivisionTemplate, EquipmentType, WarMode, World, equipment_inventory};
use aoww_core::testkit::equipment::division_combat;
use aoww_core::testkit::equipment::grant_design_template_bonus;
use std::collections::BTreeMap;
use std::sync::Arc;

use aoww_core::testkit::script;
type DesignFixture = (World, u16, u32, u32, BTreeMap<String, String>);

fn fixture() -> Option<DesignFixture> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    activate_equipment_designs(&mut w, CountryId(c));
    w.experience.army_experience[c as usize] = 50_000;
    let a = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(c), "GER_porsche_organization").unwrap();
    let b = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(c), "GER_daimler_benz_organization").unwrap();
    for (m, soft, cost) in [(a, 0.5, 5.0), (b, 0.2, 7.0)] {
        let org = w.production.mio.mios[m as usize].org as usize;
        let d = &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org];
        d.available = None;
        d.visible = None;
        d.equipment_type = vec!["light_tank_chassis".into()];
        d.initial_trait = Some(aoww_core::mio::MioTrait {
            equipment_bonus: vec![("soft_attack".into(), soft), ("reliability".into(), 0.1), ("build_cost_ic".into(), -0.2)],
            ..Default::default()
        });
        d.on_design_team_assigned_to_variant = Some(script("FROM = { add_to_variable = { var = variant_assigned value = 1 } }"));
        w.production.mio.mios[m as usize].design_change_base = Some((cost * 1000.0) as u32);
    }
    Some((w, c, a, b, BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon".into())])))
}
fn count(w: &World, c: u16) -> f64 {
    w.script_vars.country_vars[c as usize].get("variant_assigned").copied().unwrap_or(0.0)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.0001, "{a} != {b}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual native modular tank design")]
fn actual_land_design_uses_one_strongest_stable_grant_without_discounting_mio_or_failed_work() {
    let Some((mut w, c, m, _, modules)) = fixture() else {
        return;
    };
    let upgrades = BTreeMap::new();
    let (_, base, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades_and_mio(
        &w,
        CountryId(c),
        "light_tank_chassis_1",
        "Finite",
        None,
        &modules,
        &upgrades,
        None,
    )
    .unwrap();
    let weak = grant_design_template_bonus(&mut w, CountryId(c), "same reward".into(), vec!["light_tank_chassis".into()], 3, 0.1).unwrap();
    let first = grant_design_template_bonus(&mut w, CountryId(c), "same reward".into(), vec!["light_tank_chassis".into()], 1, 0.5).unwrap();
    let second =
        grant_design_template_bonus(&mut w, CountryId(c), "same reward".into(), vec!["light_tank_chassis".into()], 2, 0.5).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let (_, cost, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades_and_mio(
        &w,
        CountryId(c),
        "light_tank_chassis_1",
        "Finite",
        None,
        &modules,
        &upgrades,
        Some(m),
    )
    .unwrap();
    assert_eq!(cost, (base as f64 * 0.5).round() as i32 + 500);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "preview leaves all independent grant uses unchanged");
    w.experience.army_experience[c as usize] = cost - 1;
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert!(
            aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
                &mut w,
                CountryId(c),
                "light_tank_chassis_1",
                "Finite",
                None,
                &modules,
                &upgrades,
                Some(m)
            )
            .is_err()
        )
    );
    w.experience.army_experience[c as usize] = 50_000;
    let next = w.countries.next_design_template_bonus_id;
    let (_, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "Finite",
        None,
        &modules,
        &upgrades,
        Some(m),
    )
    .unwrap();
    assert_eq!(paid, cost);
    assert!(!w.countries.design_template_bonuses.iter().any(|g| g.id == first));
    assert_eq!(w.countries.design_template_bonuses.iter().find(|g| g.id == second).unwrap().uses, 2);
    assert_eq!(w.countries.design_template_bonuses.iter().find(|g| g.id == weak).unwrap().uses, 3);
    assert_eq!(w.countries.next_design_template_bonus_id, next);
    let committed = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Finite",
            None,
            &modules,
            &upgrades,
            Some(m)
        )
        .is_err()
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), committed, "rejected repeat cannot spend a second grant");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_variant_preview_cost_snapshot_and_immutable_derivation() {
    let Some((mut w, c, a, b, modules)) = fixture() else { return };
    let empty = BTreeMap::new();
    let no_modules: BTreeMap<String, String> = BTreeMap::new();
    let (_, base, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades_and_mio(
        &w,
        CountryId(c),
        "light_tank_chassis_1",
        "Plain",
        None,
        &modules,
        &empty,
        None,
    )
    .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let (raw, cost, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades_and_mio(
        &w,
        CountryId(c),
        "light_tank_chassis_1",
        "Bound",
        None,
        &modules,
        &empty,
        Some(a),
    )
    .unwrap();
    assert_eq!(cost, base + 500);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "preview has no callback, funds, XP or design state");
    let xp = w.experience.army_experience[c as usize];
    let (id, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "Bound",
        None,
        &modules,
        &empty,
        Some(a),
    )
    .unwrap();
    assert_eq!(paid, cost);
    assert_eq!(w.experience.army_experience[c as usize], xp - cost);
    assert_eq!(count(&w, c), 1.0);
    let original = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().clone();
    assert_eq!(original.plan, raw);
    close(original.combat_stats().soft_attack as f64, raw.combat_stats().soft_attack as f64 * 1.5);
    close(original.equipment_stat("reliability").unwrap(), raw.stats["reliability"] * 1.1);
    assert!(original.effective_ic_cost() < raw.ic_cost);
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 1, 0.0, None, true).unwrap();
    let (_, same_cost, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
        &w,
        CountryId(c),
        "light_tank_chassis_1",
        "Same team",
        Some(id),
        &no_modules,
        &empty,
    )
    .unwrap();
    assert_eq!(same_cost, 0, "same team does not charge its change cost");
    let (same, _) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "Same team",
        Some(id),
        &no_modules,
        &empty,
    )
    .unwrap();
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), same).unwrap().design_team,
        original.design_team
    );
    let (next, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "Changed team",
        Some(id),
        &no_modules,
        &empty,
        Some(b),
    )
    .unwrap();
    assert_eq!(paid, 700);
    assert_ne!(next, id);
    close(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), next).unwrap().combat_stats().soft_attack as f64,
        raw.combat_stats().soft_attack as f64 * 1.2,
    );
    let (removed, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "Removed team",
        Some(id),
        &no_modules,
        &empty,
        None,
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), removed).unwrap().mio_equipment_bonus.is_empty()
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().mio_equipment_bonus,
        original.mio_equipment_bonus
    );
    assert_eq!(w.production.production_lines[c as usize].last().unwrap().design_id, id);
    assert_eq!(count(&w, c), 3.0, "each newly assigned variant once; removal has no team callback");
    let org = w.production.mio.mios[a as usize].org as usize;
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org].initial_trait.as_mut().unwrap().equipment_bonus[0].1 = 2.0;
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().mio_equipment_bonus,
        original.mio_equipment_bonus,
        "later traits keep old pieces intact"
    );
    let production = mio_production_for_design(&w, a, EquipmentType::Tanks, id);
    assert_eq!(production.cost, 0.0, "manufacturer does not apply the designer's IC bonus twice");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_variant_invalid_owner_category_xp_and_overflow_are_atomic() {
    let Some((mut w, c, a, _, modules)) = fixture() else { return };
    let empty = BTreeMap::new();
    let foreign = w.production.mio.mios.iter().enumerate().find(|(_, i)| i.country != c).map(|(m, _)| m as u32).unwrap();
    for mio in [Some(foreign), Some(u32::MAX)] {
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
                &mut w,
                CountryId(c),
                "light_tank_chassis_1",
                "Invalid",
                None,
                &modules,
                &empty,
                mio
            )
            .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
            &mut w,
            CountryId(c),
            "medium_tank_chassis_1",
            "Wrong archetype",
            None,
            &modules,
            &empty,
            Some(a)
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.experience.army_experience[c as usize] = 0;
    let before = aoww_core::sim::world_day::checksum(&w);
    let branches = (w.experience.navy_experience[c as usize], w.air.experience[c as usize]);
    assert!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "No XP",
            None,
            &modules,
            &empty,
            Some(a)
        )
        .unwrap_err()
        .to_string()
        .contains("experience")
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!((w.experience.navy_experience[c as usize], w.air.experience[c as usize]), branches);
    assert_eq!(count(&w, c), 0.0);
    w.experience.army_experience[c as usize] = 50_000;
    w.equipment.next_design_id = u32::MAX;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Overflow",
            None,
            &modules,
            &empty,
            Some(a)
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let org = w.production.mio.mios[a as usize].org as usize;
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org].available = Some(script("always = no"));
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::equipment_designs::preview_player_design_with_upgrades_and_mio(
            &w,
            CountryId(c),
            "light_tank_chassis_1",
            "Unavailable",
            None,
            &modules,
            &empty,
            Some(a)
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_variant_script_assignment_hook_funds_and_idempotence() {
    let Some((mut w, c, a, _, _)) = fixture() else { return };
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().defines).mio_variant_funds = 1.0;
    let before = w.production.mio.mios[a as usize].funds;
    let xp = w.experience.army_experience[c as usize];
    let reward = script(
        "create_equipment_variant = { name = ScriptMio type = light_tank_chassis_1 allow_without_tech = yes design_team = mio:GER_porsche_organization modules = { main_armament_slot = tank_small_cannon } }",
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, c);
    let id = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().design_team,
        Some(w.production.mio.mios[a as usize].org)
    );
    assert_eq!(count(&w, c), 1.0);
    assert_eq!(w.production.mio.mios[a as usize].funds, before + 100);
    assert_eq!(w.experience.army_experience[c as usize], xp, "script grants do not spend player designer XP");
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, c);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "duplicate script grant does not repeat hook or funds");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant = { name = InvalidMio type = light_tank_chassis_1 design_team = mio:missing }"),
        c,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_variant_original_defaults_and_real_german_organization() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    assert_eq!(w.st.defines.mio_design_team_change_xp_cost, 0.0);
    assert_eq!(w.st.defines.mio_variant_funds, 0.0);
    let c = data.tag("GER").unwrap();
    let m = w
        .production
        .mio
        .mios
        .iter()
        .enumerate()
        .find(|(m, i)| {
            i.country == c
                && aoww_core::sim::mio::mio_can_design_equipment(
                    &w,
                    aoww_types::CountryId(c),
                    "light_tank_chassis_1",
                    EquipmentType::Tanks,
                    *m as u32,
                )
        })
        .map(|(m, _)| m as u32)
        .expect("a real German light tank organization is available");
    let token = aoww_core::sim::mio::mio_def(&w, m).unwrap().token.clone();
    w.research.researched[c as usize].fill(true);
    activate_equipment_designs(&mut w, CountryId(c));
    w.experience.army_experience[c as usize] = 50_000;
    let org = w.production.mio.mios[m as usize].org;
    let modules = BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon".into())]);
    let (_, plain, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades_and_mio(
        &w,
        CountryId(c),
        "light_tank_chassis_1",
        "UnboundReal",
        None,
        &modules,
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    let (id, cost) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "BoundReal",
        None,
        &modules,
        &BTreeMap::new(),
        Some(m),
    )
    .unwrap();
    assert_eq!(cost, plain, "vanilla's zero change fee is preserved");
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().design_team, Some(org));
    assert_eq!(w.st.mio.organizations[org as usize].token, token);
    assert!(equipment_designs_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_variant_issued_snapshot_changes_only_receiving_division_combat() {
    let Some((mut w, c, a, _, modules)) = fixture() else { return };
    let (plain, _) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "CombatPlain",
        None,
        &modules,
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    let (bound, _) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(c),
        "light_tank_chassis_1",
        "CombatBound",
        None,
        &modules,
        &BTreeMap::new(),
        Some(a),
    )
    .unwrap();
    w.training_state.templates[c as usize][2] =
        DivisionTemplate { id: 2, name: "MIO battle fixture".into(), kind: DivisionKind::Armor, tank_battalions: 4, ..Default::default() };
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(c));
    let need = w.training_state.templates[c as usize][2].equipment_costs_from(&w.st.unit_data)[3];
    assert!(need > 0);
    let mut ids = Vec::new();
    for model in [plain, bound] {
        let __cap = w.capital[c as usize].raw();
        let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
        let id = d.id;
        w.divisions.push(d);
        aoww_core::sim::equipment_inventory::assign_named_equipment(
            &mut w,
            id,
            d.strength,
            equipment_inventory::EquipmentLots(BTreeMap::from([(model, need)]), Default::default(), Default::default()),
        );
        ids.push(id);
    }
    let soft = |w: &World, id| division_combat(w, w.divisions.iter().find(|d| d.id == id).unwrap()).unwrap().profile.soft_attack as f64;
    let unbound = soft(&w, ids[0]);
    assert!(unbound > 0.0);
    close(soft(&w, ids[1]), unbound * 1.5);
    let org = w.production.mio.mios[a as usize].org as usize;
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org].initial_trait.as_mut().unwrap().equipment_bonus[0].1 = 3.0;
    close(soft(&w, ids[0]), unbound);
    close(soft(&w, ids[1]), unbound * 1.5);
}
