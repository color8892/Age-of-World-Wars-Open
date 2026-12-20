//! Per-model priority and blocked models of a template's equipment policy (v108).
use aoww_core::sim::CountryId;
use aoww_core::sim::equipment_refit::draw_template_equipment;
use aoww_core::sim::equipment_refit::set_equipment_policy;
use aoww_core::sim::equipment_refit::template_equipment_available;
use aoww_core::sim::{WarMode, World};

/// Germany with three named rifle models, 50 of each in stock and nothing else, and the index
/// of a template that uses rifles.
fn fixture() -> Option<(World, u16, u8, [u32; 3])> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    let mut models = [0u32; 3];
    for (i, name) in ["Rifle A", "Rifle B", "Rifle C"].iter().enumerate() {
        let text = format!("create_equipment_variant = {{ name = \"{name}\" type = infantry_equipment_1 allow_without_tech = yes }}");
        let script = aoww_core::pdx::parse(&text).0;
        aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
        models[i] = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    }
    w.equipment.stockpiles[c as usize] = [0; aoww_core::sim::KINDS];
    w.equipment.captured[c as usize] = [0; aoww_core::sim::KINDS];
    w.equipment.named_inventory.stock[c as usize].0.clear();
    w.equipment.named_inventory.captured[c as usize].0.clear();
    for &m in &models {
        let design = aoww_core::sim::equipment_inventory::equipment_design_any(&w, m).unwrap().clone();
        aoww_core::sim::equipment_inventory::change_named_stock(
            &mut w,
            CountryId(c),
            CountryId(c),
            &design.plan.equipment,
            &design.name,
            50,
        )
        .unwrap();
    }
    let t = w.training_state.templates[c as usize]
        .iter()
        .position(|t| t.equipment_costs_from(&w.st.unit_data)[0] > 0 && !t.mixed_armor())
        .unwrap() as u8;
    Some((w, c, t, models))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn models_are_issued_in_priority_order() {
    let Some((mut w, c, t, [a, b, _])) = fixture() else { return };
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[b, a], &[], false, false).unwrap();
    let (n, lots) = draw_template_equipment(&mut w, c as usize, t, 0, 70, false);
    assert_eq!(n, 70);
    assert_eq!((lots.count(b), lots.count(a)), (50, 20), "B first, then A");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn blocked_models_are_never_issued() {
    let Some((mut w, c, t, [a, b, cc])) = fixture() else { return };
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[], &[b], false, false).unwrap();
    assert_eq!(template_equipment_available(&w, c as usize, t, 0, false), 100);
    let (n, lots) = draw_template_equipment(&mut w, c as usize, t, 0, 120, false);
    assert_eq!(n, 100, "only A and C");
    assert_eq!(lots.count(b), 0);
    assert_eq!(lots.count(a) + lots.count(cc), 100);
    assert_eq!(w.equipment.named_inventory.stock[c as usize].count(b), 50, "B stays in the stockpile");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn a_strict_policy_uses_only_its_listed_models_in_order() {
    let Some((mut w, c, t, [a, b, cc])) = fixture() else { return };
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[cc, a], &[], false, true).unwrap();
    assert_eq!(template_equipment_available(&w, c as usize, t, 0, false), 100);
    let (n, lots) = draw_template_equipment(&mut w, c as usize, t, 0, 120, false);
    assert_eq!((n, lots.count(cc), lots.count(a), lots.count(b)), (100, 50, 50, 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn bad_priority_lists_are_refused_and_empty_ones_clear_the_policy() {
    let Some((mut w, c, t, [a, b, _])) = fixture() else { return };
    assert!(
        aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[a, a], &[], false, false).is_err(),
        "listed twice"
    );
    assert!(
        aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[a], &[a], false, false).is_err(),
        "both preferred and blocked"
    );
    assert!(
        aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[], &[b], false, true).is_err(),
        "strict needs a model"
    );
    assert!(
        aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[999_999], &[], false, false).is_err(),
        "unknown design"
    );
    assert!(
        aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 3, &[a], &[], false, false).is_err(),
        "a rifle is not a tank"
    );
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[a], &[b], true, false).unwrap();
    // The single-model setter keeps the blocked list.
    set_equipment_policy(&mut w, CountryId(c), t, 0, a, true).unwrap();
    assert_eq!(aoww_core::sim::equipment_refit::preferred_equipment(&w, CountryId(c), t, 0).unwrap().blocked, vec![b]);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut w, CountryId(c), t, 0, &[], &[], false, false).unwrap();
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&w, CountryId(c), t, 0).is_none());
}
