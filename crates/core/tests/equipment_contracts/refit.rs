//! Data-free rules of `equipment_refit.rs`: model priority and blocking, policy upkeep,
//! transactional template conversion, automatic upgrades and the pure draw/refund helpers.
use super::fixture::{Fixture, INF_NEED, TANK_NEED, fixture};
use aoww_core::sim::equipment_inventory::EquipmentLots;
use aoww_core::sim::equipment_inventory::named_equipment_kinds;
use aoww_core::sim::equipment_readiness::equipment_deficits_valid;
use aoww_core::sim::equipment_refit::clear_incompatible_equipment_policies;
use aoww_core::sim::equipment_refit::draw_template_equipment;
use aoww_core::sim::equipment_refit::eligible_models;
use aoww_core::sim::equipment_refit::replenish_training_armor;
use aoww_core::sim::equipment_refit::retool;
use aoww_core::sim::equipment_refit::set_equipment_policy;
use aoww_core::sim::equipment_refit::template_equipment_available;
use aoww_core::sim::equipment_refit::upgrade_equipment;
use aoww_core::sim::equipment_refit::upgrade_training_equipment;
use aoww_core::sim::equipment_refit::{
    EquipmentPolicy, available, draw_eligible, draw_in_order, draw_model, draw_preferred, refit_requirements, refund, subtract_refit_lots,
};
use aoww_core::sim::{CountryId, DivisionKind};
use aoww_core::sim::{FULL, KINDS, Training};

fn lots(entries: &[(u32, i64)]) -> EquipmentLots {
    let mut l = EquipmentLots::default();
    for &(id, n) in entries {
        l.0.insert(id, n);
    }
    l
}

/// Fixture with 50 of each rifle model in the national stock.
fn rifles_50() -> Fixture {
    let mut f = fixture();
    for m in f.rifles {
        f.stock(m, 50);
    }
    f
}

// ---- priority, blocking, strictness -------------------------------------------------------

#[test]
fn priority_order_is_issued_best_first_then_the_unlisted_models() {
    let mut f = rifles_50();
    let [a, b, c_] = f.rifles;
    let (c, t) = (f.c, f.inf);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[b, a], &[], false, false).unwrap();
    let (n, got) = draw_template_equipment(&mut f.w, c as usize, t, 0, 70, false);
    assert_eq!((n, got.count(b), got.count(a), got.count(c_)), (70, 50, 20, 0), "B first, then A");
    assert_eq!(f.w.equipment.stockpiles[c as usize][0], 80);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(b), 0);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(a), 30);
    // The listed models are exhausted for a larger draw; the unlisted C fills the rest.
    let (n, got) = draw_template_equipment(&mut f.w, c as usize, t, 0, 100, false);
    assert_eq!((n, got.count(a), got.count(c_)), (80, 30, 50), "non strict: anything else may follow the list");
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn blocked_models_are_neither_available_nor_issued() {
    let mut f = rifles_50();
    let [a, b, c_] = f.rifles;
    let (c, t) = (f.c, f.inf);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[], &[b], false, false).unwrap();
    assert_eq!(template_equipment_available(&f.w, c as usize, t, 0, false), 100);
    let (n, got) = draw_template_equipment(&mut f.w, c as usize, t, 0, 120, false);
    assert_eq!((n, got.count(a), got.count(b), got.count(c_)), (100, 50, 0, 50));
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(b), 50, "B stays in the stockpile");
    assert_eq!(f.w.equipment.stockpiles[c as usize][0], 50, "and the national total still counts it");
}

#[test]
fn a_strict_policy_issues_only_its_listed_models_in_order() {
    let mut f = rifles_50();
    let [a, b, c_] = f.rifles;
    let (c, t) = (f.c, f.inf);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[c_, a], &[], false, true).unwrap();
    assert_eq!(template_equipment_available(&f.w, c as usize, t, 0, false), 100);
    let (n, got) = draw_template_equipment(&mut f.w, c as usize, t, 0, 60, false);
    assert_eq!((n, got.count(c_), got.count(a), got.count(b)), (60, 50, 10, 0));
    let (n, got) = draw_template_equipment(&mut f.w, c as usize, t, 0, 100, false);
    assert_eq!((n, got.count(a), got.count(b)), (40, 40, 0), "B is never drawn, the draw stops short");
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(b), 50);
}

#[test]
fn strict_policy_hides_anonymous_stock_from_availability() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let (c, t) = (f.c, f.inf);
    f.w.equipment.stockpiles[c as usize][0] = 500;
    f.stock(a, 30);
    assert_eq!(template_equipment_available(&f.w, c as usize, t, 0, false), 530, "no policy: everything counts");
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[a], &[], false, true).unwrap();
    assert_eq!(template_equipment_available(&f.w, c as usize, t, 0, false), 30, "strict: only the named model");
}

#[test]
fn foreign_models_are_drawn_only_when_the_template_allows_foreign_equipment() {
    let mut f = fixture();
    let (c, t) = (f.c, f.inf);
    let foreign = f.foreign_rifle();
    f.w.equipment.captured[c as usize][0] = 40;
    f.w.equipment.named_inventory.captured[c as usize].0.insert(foreign, 40);
    assert_eq!(template_equipment_available(&f.w, c as usize, t, 0, false), 0);
    assert_eq!(template_equipment_available(&f.w, c as usize, t, 0, true), 40);
    let (n, got) = draw_template_equipment(&mut f.w, c as usize, t, 0, 100, false);
    assert_eq!((n, got.count(foreign)), (0, 0));
    let (n, got) = draw_template_equipment(&mut f.w, c as usize, t, 0, 100, true);
    assert_eq!((n, got.count(foreign)), (40, 40));
    assert_eq!(f.w.equipment.captured[c as usize][0], 0);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn bad_priority_lists_are_refused_without_touching_policies() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    let [tank, _] = f.tanks;
    let (c, t) = (f.c, f.inf);
    let foreign = f.foreign_rifle();
    for (order, blocked, strict, kind, why) in [
        (vec![a, a], vec![], false, 0, "listed twice"),
        (vec![a], vec![a], false, 0, "preferred and blocked"),
        (vec![], vec![b], true, 0, "strict without a model"),
        (vec![999_999], vec![], false, 0, "unknown design"),
        (vec![tank], vec![], false, 0, "a tank is not a rifle"),
        (vec![a], vec![], false, 3, "an infantry template has no tank need"),
        (vec![foreign], vec![], false, 0, "foreign model on a template that forbids it"),
    ] {
        assert!(
            aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, kind, &order, &blocked, false, strict)
                .is_err(),
            "{why}"
        );
        assert!(f.w.equipment.equipment_policies.is_empty(), "{why}");
    }
    assert!(
        aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), 99, 0, &[a], &[], false, false).is_err(),
        "template index out of range"
    );
    f.w.training_state.templates[c as usize][t as usize].foreign_equipment = true;
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[foreign, a], &[], false, false).unwrap();
}

#[test]
fn priority_policy_is_stored_sorted_replaced_and_cleared() {
    let mut f = fixture();
    let [a, b, c_] = f.rifles;
    let [tank, _] = f.tanks;
    let (c, t, armor) = (f.c, f.inf, f.armor);
    let (tid, aid) = (f.w.training_state.templates[c as usize][t as usize].id, f.w.training_state.templates[c as usize][armor as usize].id);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), armor, 3, &[tank], &[], true, false).unwrap();
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[a, b], &[c_], true, false).unwrap();
    let p = aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).unwrap().clone();
    assert_eq!((p.design, p.more, p.blocked, p.automatic, p.strict), (a, vec![b], vec![c_], true, false));
    let keys: Vec<_> = f.w.equipment.equipment_policies.iter().map(|p| (p.template, p.kind)).collect();
    assert_eq!(keys, {
        let mut k = vec![(tid, 0), (aid, 3)];
        k.sort();
        k
    });
    // Blocking only: no order, so nothing is automatic even when asked.
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[], &[c_], true, false).unwrap();
    let p = aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).unwrap();
    assert_eq!((p.design, p.automatic), (0, false));
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[], &[], false, false).unwrap();
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).is_none());
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), armor, 3).is_some(), "other categories are untouched");
}

#[test]
fn single_model_policy_keeps_blocked_models_except_the_chosen_one() {
    let mut f = fixture();
    let [a, b, c_] = f.rifles;
    let (c, t) = (f.c, f.inf);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), t, 0, &[], &[b, c_], false, false).unwrap();
    set_equipment_policy(&mut f.w, CountryId(c), t, 0, a, true).unwrap();
    let p = aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).unwrap();
    assert_eq!((p.design, p.automatic, p.strict, p.blocked.clone()), (a, true, false, vec![b, c_]));
    // Choosing a blocked model unblocks only that one.
    set_equipment_policy(&mut f.w, CountryId(c), t, 0, b, false).unwrap();
    assert_eq!(aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).unwrap().blocked, vec![c_]);
    aoww_core::sim::equipment_refit::set_equipment_policy_mode(&mut f.w, CountryId(c), t, 0, a, true, true).unwrap();
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).unwrap().strict);
    // Design 0 removes the whole policy, blocked models included.
    set_equipment_policy(&mut f.w, CountryId(c), t, 0, 0, false).unwrap();
    assert!(aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).is_none());
}

#[test]
fn single_model_policy_rejects_unusable_choices() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let [tank, _] = f.tanks;
    let (c, t, armor) = (f.c, f.inf, f.armor);
    assert!(set_equipment_policy(&mut f.w, CountryId(c), t, 3, tank, false).is_err(), "template without tanks");
    assert!(set_equipment_policy(&mut f.w, CountryId(c), armor, 0, a, false).is_err(), "template without rifles");
    assert!(set_equipment_policy(&mut f.w, CountryId(c), t, 0, tank, false).is_err(), "model of another family");
    assert!(set_equipment_policy(&mut f.w, CountryId(c), t, 0, 424_242, false).is_err(), "unknown model");
    assert!(set_equipment_policy(&mut f.w, CountryId(c), t, KINDS, 0, false).is_err(), "category out of range");
    assert!(set_equipment_policy(&mut f.w, CountryId(c), 99, 0, a, false).is_err(), "unknown template");
    let foreign = f.foreign_rifle();
    assert!(set_equipment_policy(&mut f.w, CountryId(c), t, 0, foreign, false).is_err(), "foreign model, foreign equipment off");
    assert!(f.w.equipment.equipment_policies.is_empty());
}

#[test]
fn model_fit_follows_family_and_category() {
    let f = fixture();
    let templates = &f.w.training_state.templates[f.c as usize];
    let (inf, armor) = (&templates[f.inf as usize], &templates[f.armor as usize]);
    for m in f.rifles {
        assert!(aoww_core::sim::equipment_refit::model_fits(&f.w, inf, m, 0));
        assert!(!aoww_core::sim::equipment_refit::model_fits(&f.w, inf, m, 3), "right family, wrong category");
        assert!(!aoww_core::sim::equipment_refit::model_fits(&f.w, armor, m, 0), "template needs no rifles");
    }
    for m in f.tanks {
        assert!(aoww_core::sim::equipment_refit::model_fits(&f.w, armor, m, 3));
        assert!(!aoww_core::sim::equipment_refit::model_fits(&f.w, inf, m, 3));
    }
    assert!(!aoww_core::sim::equipment_refit::model_fits(&f.w, inf, 123_456, 0), "unknown model");
    assert_eq!(eligible_models(&f.w, inf, 0).len(), 3);
    assert_eq!(eligible_models(&f.w, armor, 3).len(), 2);
    assert!(eligible_models(&f.w, inf, 3).is_empty());
}

#[test]
fn clearing_incompatible_policies_drops_models_a_template_can_no_longer_use() {
    let mut f = fixture();
    let [a, b, c_] = f.rifles;
    let (c, t) = (f.c, f.inf);
    let foreign = f.foreign_rifle();
    let tid = f.w.training_state.templates[c as usize][t as usize].id;
    // Foreign equipment is off, so the foreign lead of the order cannot stay.
    f.w.equipment.equipment_policies.push(EquipmentPolicy {
        owner: c,
        template: tid,
        kind: 0,
        design: foreign,
        automatic: true,
        strict: true,
        more: vec![a, b],
        blocked: vec![c_, 777_777],
    });
    clear_incompatible_equipment_policies(&mut f.w, CountryId(c), t);
    let p = aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).unwrap();
    assert_eq!((p.design, p.more.clone(), p.strict, p.automatic), (a, vec![b], true, true));
    assert_eq!(p.blocked, vec![c_], "an unknown blocked model is forgotten");
    // The template stops using rifles: the whole policy goes.
    f.w.training_state.templates[c as usize][t as usize].infantry_battalions = 0;
    clear_incompatible_equipment_policies(&mut f.w, CountryId(c), t);
    assert!(f.w.equipment.equipment_policies.is_empty());
    // A template that no longer exists is ignored.
    clear_incompatible_equipment_policies(&mut f.w, CountryId(c), 99);
}

#[test]
fn clearing_a_policy_whose_models_all_vanish_keeps_remaining_blocks_and_lifts_strictness() {
    let mut f = fixture();
    let [a, _, c_] = f.rifles;
    let (c, t) = (f.c, f.inf);
    let foreign = f.foreign_rifle();
    let tid = f.w.training_state.templates[c as usize][t as usize].id;
    f.w.equipment.equipment_policies.push(EquipmentPolicy {
        owner: c,
        template: tid,
        kind: 0,
        design: foreign,
        automatic: false,
        strict: true,
        more: vec![],
        blocked: vec![a, c_],
    });
    // A policy of another country on the same template id must not be touched.
    f.w.equipment.equipment_policies.push(EquipmentPolicy {
        owner: 1,
        template: tid,
        kind: 0,
        design: foreign,
        strict: true,
        ..Default::default()
    });
    clear_incompatible_equipment_policies(&mut f.w, CountryId(c), t);
    let p = aoww_core::sim::equipment_refit::preferred_equipment(&f.w, CountryId(c), t, 0).unwrap();
    assert_eq!((p.design, p.strict, p.blocked.clone()), (0, false, vec![a, c_]));
    assert_eq!(f.w.equipment.equipment_policies.iter().filter(|p| p.owner == 1).count(), 1);
}

// ---- transactional conversion -------------------------------------------------------------

fn totals(f: &Fixture, id: u32) -> [i64; KINDS] {
    let d = f.w.divisions.iter().find(|d| d.id == id).unwrap();
    let held = aoww_core::sim::equipment_readiness::division_equipment_held(&f.w, d);
    let c = f.c as usize;
    core::array::from_fn(|k| f.w.equipment.stockpiles[c][k] + f.w.equipment.captured[c][k] + held[k])
}

#[test]
fn converting_between_families_returns_named_models_and_waits_for_the_new_ones() {
    let mut f = fixture();
    let [tank, _] = f.tanks;
    let (c, inf, armor) = (f.c, f.inf, f.armor);
    let id = f.division(armor);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(tank, TANK_NEED)]));
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().exp = 8000;
    let mp = f.w.pools.manpower[c as usize];
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), inf, &[id]).unwrap();
    let d = f.w.divisions.iter().find(|d| d.id == id).unwrap();
    // A template never costs under 1000 men: 1000 men become 500/1000 of a 2000 man division.
    assert_eq!((d.strength, d.template_id, d.exp), (500, inf, 4000), "all battalions replaced: half the experience");
    assert_eq!(f.w.pools.manpower[c as usize], mp);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(tank), TANK_NEED, "tanks go back by model");
    assert_eq!(f.w.equipment.stockpiles[c as usize][3], TANK_NEED);
    assert!(!f.w.equipment.named_inventory.divisions.contains_key(&id));
    // Rifles are not in stock: the division is short exactly its requirement.
    assert_eq!(
        aoww_core::sim::equipment_readiness::division_equipment_missing(&f.w, d),
        aoww_core::sim::equipment_readiness::division_equipment_required(&f.w, d)
    );
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_required(&f.w, d)[0], INF_NEED * 2 * 500 / 1000);
    assert!(equipment_deficits_valid(&f.w));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn conversion_draws_the_new_family_from_stock_when_available() {
    let mut f = fixture();
    let [tank, _] = f.tanks;
    let [a, b, _] = f.rifles;
    let (c, inf, armor) = (f.c, f.inf, f.armor);
    f.stock(a, 50);
    f.stock(b, 80);
    let id = f.division(armor);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(tank, TANK_NEED)]));
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), inf, 0, &[b], &[], false, false).unwrap();
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), inf, &[id]).unwrap();
    let d = f.w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(d.strength, 500);
    assert!(!f.w.equipment.equipment_deficits.contains_key(&id), "100 rifles are needed and 130 were in stock");
    let issued = &f.w.equipment.named_inventory.divisions[&id];
    assert_eq!((issued.strength, issued.lots.count(b), issued.lots.count(a)), (500, 80, 20), "the preferred model first");
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(b), 0);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(a), 30);
    assert_eq!(f.w.equipment.stockpiles[c as usize][0], 30);
    assert_eq!(f.w.equipment.stockpiles[c as usize][3], TANK_NEED);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn conversion_to_a_smaller_manpower_template_returns_the_men_and_tops_up_equipment() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let [tank, _] = f.tanks;
    let (c, inf, armor) = (f.c, f.inf, f.armor);
    f.stock(tank, 80);
    let id = f.division(inf);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 2 * INF_NEED)]));
    let mp = f.w.pools.manpower[c as usize];
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), armor, &[id]).unwrap();
    let d = f.w.divisions.iter().find(|d| d.id == id).unwrap();
    // 2000 men fill one full 1000 man division (a template costs at least 1000); 1000 return.
    assert_eq!(d.strength, FULL);
    assert_eq!(f.w.pools.manpower[c as usize], mp + 1000);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(a), 2 * INF_NEED, "all rifles come back");
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots.count(tank), TANK_NEED);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(tank), 30);
    assert!(!f.w.equipment.equipment_deficits.contains_key(&id));
    assert_eq!(f.w.divisions.iter().find(|d| d.id == id).unwrap().kind, DivisionKind::Armor);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn conversion_within_a_family_keeps_what_fits_and_returns_the_excess() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    let (c, inf) = (f.c, f.inf);
    let small = f.small_inf();
    let id = f.division(inf);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 120), (b, 80)]));
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), small, 0, &[b], &[], false, false).unwrap();
    let before = totals(&f, id);
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), small, &[id]).unwrap();
    let after = totals(&f, id);
    assert_eq!(before[0], after[0], "rifles are conserved across the conversion");
    let kept = &f.w.equipment.named_inventory.divisions[&id].lots;
    // The new template needs 100: the preferred B (80) stays, then 20 of A. 100 are returned.
    assert_eq!((kept.count(b), kept.count(a)), (80, 20));
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(a), 100);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(b), 0);
    assert_eq!(f.w.equipment.stockpiles[c as usize][0], 100);
    // 2000 men in a 1000 man division: the strength caps at full and 1000 men return.
    assert_eq!(f.w.divisions.iter().find(|d| d.id == id).unwrap().strength, FULL);
    assert!(!f.w.equipment.equipment_deficits.contains_key(&id));
}

#[test]
fn conversion_does_not_keep_blocked_models_or_models_outside_a_strict_list() {
    for strict in [false, true] {
        let mut f = fixture();
        let [a, b, c_] = f.rifles;
        let (c, inf) = (f.c, f.inf);
        let small = f.small_inf();
        f.stock(c_, 100);
        let id = f.division(inf);
        aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 100), (b, 100)]));
        if strict {
            aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), small, 0, &[b], &[], false, true).unwrap();
        } else {
            aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), small, 0, &[], &[a], false, false).unwrap();
        }
        aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), small, &[id]).unwrap();
        let kept = &f.w.equipment.named_inventory.divisions[&id].lots;
        assert_eq!((kept.count(a), kept.count(b), kept.count(c_)), (0, 100, 0), "strict={strict}");
        assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(a), 100, "A went back to stock");
        assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(b), 0, "B exactly fills the 100 needed");
        assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(c_), 100, "C was not needed");
    }
}

#[test]
fn anonymous_rifles_stay_with_a_compatible_division_and_the_excess_returns_anonymously() {
    let mut f = fixture();
    let (c, inf) = (f.c, f.inf);
    let small = f.small_inf();
    let id = f.division(inf);
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), small, &[id]).unwrap();
    assert_eq!(f.held(id)[0], INF_NEED);
    assert_eq!(f.w.equipment.stockpiles[c as usize][0], INF_NEED, "the surplus 100 are back in the national stock");
    assert!(f.w.equipment.named_inventory.stock[c as usize].is_empty(), "no model identity is invented");
    assert!(!f.w.equipment.equipment_deficits.contains_key(&id));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn partial_strength_conversion_scales_issued_models_and_conserves_manpower() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let (c, inf) = (f.c, f.inf);
    let small = f.small_inf();
    let id = f.division(inf);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 2 * INF_NEED)]));
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 500;
    let mp = f.w.pools.manpower[c as usize];
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), small, &[id]).unwrap();
    let d = f.w.divisions.iter().find(|d| d.id == id).unwrap();
    // 1000 men in the field become exactly one full 1000 man division.
    assert_eq!(d.strength, FULL);
    assert_eq!(f.w.pools.manpower[c as usize], mp, "no men appear or disappear");
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots.count(a), INF_NEED);
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(a), 0, "the 100 rifles of the missing half never existed");
    assert!(!f.w.equipment.equipment_deficits.contains_key(&id));
}

#[test]
fn a_failing_conversion_leaves_the_world_untouched() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let (c, inf, armor) = (f.c, f.inf, f.armor);
    let id = f.division(inf);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 2 * INF_NEED)]));
    let foreign = {
        let loc = f.w.capital[1].raw();
        let d = aoww_core::testkit::equipment::new_division(&mut f.w, CountryId(1), loc, DivisionKind::Infantry, 0);
        let id = d.id;
        f.w.divisions.push(d);
        id
    };
    let before = aoww_core::sim::world_day::checksum(&f.w);
    assert!(
        aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), armor, &[id, foreign]).is_err(),
        "someone else's division"
    );
    assert!(
        aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), armor, &[id, u32::MAX]).is_err(),
        "unknown division"
    );
    assert!(aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), 99, &[id]).is_err(), "unknown template");
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
    // Converting a division to its own template is a no-op, however often it is listed.
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), inf, &[id, id]).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
    let pair = (id, f.w.training_state.templates[c as usize][0].clone(), f.w.training_state.templates[c as usize][1].clone());
    let err = retool(&mut f.w, CountryId(c), &[pair.clone(), pair], None);
    assert_eq!(err.map_err(|e| e.to_string()), Err("division listed twice".to_owned()));
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
}

#[test]
fn retool_rejects_a_division_too_small_to_carry_over() {
    let mut f = fixture();
    let (c, inf, armor) = (f.c, f.inf, f.armor);
    let id = f.division(inf);
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 0;
    let before = aoww_core::sim::world_day::checksum(&f.w);
    assert!(aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), armor, &[id]).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
}

// ---- training queue -----------------------------------------------------------------------

fn queued(template: u8, equipment: [i64; KINDS], named: EquipmentLots) -> Training {
    Training { template_id: template, started: true, equipment, named_equipment: named, days_left: 1, ..Default::default() }
}

#[test]
fn retool_returns_a_queue_entrys_excess_equipment_and_resets_its_paid_manpower() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    let (c, inf) = (f.c, f.inf);
    let old = f.w.training_state.templates[c as usize][inf as usize].clone();
    let mut new = old.clone();
    new.infantry_battalions = 1;
    let mut eq = [0; KINDS];
    eq[0] = 2 * INF_NEED;
    f.w.training_state.training[c as usize].push(queued(inf, eq, lots(&[(a, 150), (b, 50)])));
    f.w.training_state.training[c as usize].push(queued(f.armor, [0; KINDS], EquipmentLots::default()));
    let mp = f.w.pools.manpower[c as usize];
    retool(&mut f.w, CountryId(c), &[], Some((inf, &old, &new))).unwrap();
    let q = &f.w.training_state.training[c as usize][0];
    assert_eq!(q.equipment[0], INF_NEED);
    assert_eq!(q.named_equipment.0.values().sum::<i64>(), INF_NEED);
    assert!(!q.started);
    assert_eq!(q.subject_manpower, 0);
    assert_eq!(f.w.pools.manpower[c as usize], mp + 2000, "the paid manpower of the old template is refunded");
    assert_eq!(f.w.equipment.stockpiles[c as usize][0], INF_NEED);
    let returned: i64 = [a, b].iter().map(|&m| f.w.equipment.named_inventory.stock[c as usize].count(m)).sum();
    assert_eq!(returned, INF_NEED);
    // The other template's queue entry is not part of this retool.
    let other = &f.w.training_state.training[c as usize][1];
    assert!(other.started);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn retool_refunds_colonial_and_veteran_manpower_to_their_sources() {
    let mut f = fixture();
    let (c, inf) = (f.c, f.inf);
    let old = f.w.training_state.templates[c as usize][inf as usize].clone();
    let mut new = old.clone();
    new.infantry_battalions = 1;
    let mut colonial = queued(inf, [0; KINDS], EquipmentLots::default());
    colonial.subject_manpower = 300;
    colonial.colonial_from = Some(1);
    f.w.training_state.training[c as usize].push(colonial);
    let (own, subject) = (f.w.pools.manpower[c as usize], f.w.pools.manpower[1]);
    retool(&mut f.w, CountryId(c), &[], Some((inf, &old, &new))).unwrap();
    assert_eq!(f.w.pools.manpower[c as usize], own + 2000 - 300, "the owner gets back what it paid");
    assert_eq!(f.w.pools.manpower[1], subject + 300, "the subject gets back its share");

    let mut veteran = queued(inf, [0; KINDS], EquipmentLots::default());
    veteran.veteran_manpower = true;
    f.w.training_state.training[c as usize] = vec![veteran];
    let (pool, vet) = (f.w.pools.manpower[c as usize], f.w.people.exile.veteran_manpower[c as usize]);
    retool(&mut f.w, CountryId(c), &[], Some((inf, &old, &new))).unwrap();
    assert_eq!(f.w.people.exile.veteran_manpower[c as usize], vet + 2000);
    assert_eq!(f.w.pools.manpower[c as usize], pool, "the ordinary pool is untouched");
}

#[test]
fn retool_with_an_invalid_manpower_reservation_changes_nothing() {
    let mut f = fixture();
    let (c, inf) = (f.c, f.inf);
    let old = f.w.training_state.templates[c as usize][inf as usize].clone();
    let mut new = old.clone();
    new.infantry_battalions = 1;
    let mut bad = queued(inf, [0; KINDS], EquipmentLots::default());
    bad.subject_manpower = 5000; // more than the 2000 the old template costs
    f.w.training_state.training[c as usize].push(bad);
    let before = aoww_core::sim::world_day::checksum(&f.w);
    assert_eq!(
        retool(&mut f.w, CountryId(c), &[], Some((inf, &old, &new))).map_err(|e| e.to_string()),
        Err("invalid training manpower reservation".to_owned())
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
    let mut vet = queued(inf, [0; KINDS], EquipmentLots::default());
    vet.veteran_manpower = true;
    vet.subject_manpower = 10;
    f.w.training_state.training[c as usize] = vec![vet];
    assert!(retool(&mut f.w, CountryId(c), &[], Some((inf, &old, &new))).is_err(), "exile veterans cannot carry colonial manpower");
    assert!(retool(&mut f.w, CountryId(99), &[], None).is_err(), "unknown country");
}

#[test]
fn retool_lengthens_training_only_when_the_template_content_changed() {
    let mut f = fixture();
    let (c, inf) = (f.c, f.inf);
    let old = f.w.training_state.templates[c as usize][inf as usize].clone();
    let mut renamed = old.clone();
    renamed.name = "Renamed".into();
    let mut changed = old.clone();
    changed.infantry_battalions = 1;
    let mut slow = queued(inf, [0; KINDS], EquipmentLots::default());
    slow.days_left = 1;
    f.w.training_state.training[c as usize].push(slow);
    retool(&mut f.w, CountryId(c), &[], Some((inf, &old, &renamed))).unwrap();
    assert_eq!(f.w.training_state.training[c as usize][0].days_left, 1, "same battalions and equipment: unchanged");
    retool(&mut f.w, CountryId(c), &[], Some((inf, &old, &changed))).unwrap();
    assert_eq!(
        f.w.training_state.training[c as usize][0].days_left,
        aoww_core::sim::division_template::country_training_days(&f.w, c as usize, &changed)
    );
    assert!(f.w.training_state.training[c as usize][0].days_left > 1);
}

// ---- automatic upgrades -------------------------------------------------------------------

fn auto_fixture() -> (Fixture, u32, [u32; 3]) {
    let mut f = fixture();
    let [a, b, c_] = f.rifles;
    let (c, inf) = (f.c, f.inf);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), inf, 0, &[b], &[], true, false).unwrap();
    let id = f.division(inf);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 2 * INF_NEED)]));
    f.stock(b, 25);
    f.w.supply.fill(1000);
    (f, id, [a, b, c_])
}

#[test]
fn automatic_upgrade_swaps_models_one_chunk_per_pass_and_returns_the_old_model() {
    let (mut f, id, [a, b, _]) = auto_fixture();
    let c = f.c as usize;
    let chunk = f.w.st.defines.equipment_upgrade_chunk as i64;
    assert_eq!(chunk, 10);
    upgrade_equipment(&mut f.w);
    let l = &f.w.equipment.named_inventory.divisions[&id].lots;
    assert_eq!((l.count(a), l.count(b)), (2 * INF_NEED - chunk, chunk));
    assert_eq!(f.w.equipment.named_inventory.stock[c].count(a), chunk, "the replaced rifles are back in stock");
    assert_eq!(f.w.equipment.named_inventory.stock[c].count(b), 15);
    assert_eq!(f.w.equipment.stockpiles[c][0], 25, "10 old in, 10 new out of the 25 B");
    upgrade_equipment(&mut f.w);
    upgrade_equipment(&mut f.w);
    let l = &f.w.equipment.named_inventory.divisions[&id].lots;
    assert_eq!((l.count(a), l.count(b)), (2 * INF_NEED - 25, 25), "the last chunk is only the 5 left");
    upgrade_equipment(&mut f.w);
    let after = f.w.equipment.named_inventory.divisions[&id].lots.clone();
    upgrade_equipment(&mut f.w);
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots, after, "nothing left to swap");
    assert_eq!(f.held(id)[0], 2 * INF_NEED, "the division never gains or loses rifles");
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn automatic_upgrade_never_replaces_more_than_the_division_holds() {
    let (mut f, id, [a, b, _]) = auto_fixture();
    // Only half the division is equipped; the swap is limited by what is held.
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 100;
    f.w.equipment.named_inventory.divisions.get_mut(&id).unwrap().strength = 100;
    f.w.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots = lots(&[(a, 3), (b, 20)]);
    upgrade_equipment(&mut f.w);
    let l = &f.w.equipment.named_inventory.divisions[&id].lots;
    assert_eq!(l.0.values().sum::<i64>(), 23, "total issued rifles are conserved");
    // Held at 10% strength is 20; B already covers 20 of them, so nothing more may be drawn.
    assert_eq!(f.w.equipment.named_inventory.stock[f.c as usize].count(b), 25, "no draw, the need was already met");
}

#[test]
fn automatic_upgrade_is_skipped_for_weak_unsupplied_or_occupied_divisions_and_manual_policies() {
    for case in 0..4 {
        let (mut f, id, [a, _, _]) = auto_fixture();
        let loc = f.w.divisions.iter().find(|d| d.id == id).unwrap().loc as usize;
        match case {
            0 => f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 50,
            1 => f.w.supply[loc] = 0,
            2 => f.w.controller[loc] = CountryId(1),
            _ => f.w.equipment.equipment_policies[0].automatic = false,
        }
        let held_before = f.w.equipment.named_inventory.divisions[&id].lots.clone();
        upgrade_equipment(&mut f.w);
        assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots, held_before, "case {case}");
        assert_eq!(held_before.count(a), 2 * INF_NEED);
    }
}

#[test]
fn automatic_upgrade_treats_foreign_models_like_the_template_does() {
    let (mut f, id, [a, _, _]) = auto_fixture();
    let (c, inf) = (f.c, f.inf);
    let foreign = f.foreign_rifle();
    f.w.training_state.templates[c as usize][inf as usize].foreign_equipment = true;
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), inf, 0, &[foreign], &[], true, false).unwrap();
    f.w.equipment.captured[c as usize][0] = 30;
    f.w.equipment.named_inventory.captured[c as usize].0.insert(foreign, 30);
    upgrade_equipment(&mut f.w);
    let l = &f.w.equipment.named_inventory.divisions[&id].lots;
    assert_eq!((l.count(foreign), l.count(a)), (10, 2 * INF_NEED - 10));
    assert_eq!(f.w.equipment.captured[c as usize][0], 20);
    f.w.training_state.templates[c as usize][inf as usize].foreign_equipment = false;
    upgrade_equipment(&mut f.w);
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots.count(foreign), 10, "foreign off: no more is drawn");
}

#[test]
fn training_upgrade_swaps_queued_equipment_for_the_preferred_model() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    let (c, inf) = (f.c, f.inf);
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), inf, 0, &[b], &[], false, true).unwrap();
    f.stock(b, 25);
    let mut eq = [0; KINDS];
    eq[0] = 2 * INF_NEED;
    let mut q = queued(inf, eq, lots(&[(a, 2 * INF_NEED)]));
    upgrade_training_equipment(&mut f.w, c as usize, &mut q);
    assert_eq!((q.named_equipment.count(a), q.named_equipment.count(b)), (2 * INF_NEED - 10, 10), "strict also upgrades");
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(a), 10);
    assert_eq!(f.w.equipment.stockpiles[c as usize][0], 25);
    for _ in 0..5 {
        upgrade_training_equipment(&mut f.w, c as usize, &mut q);
    }
    assert_eq!(q.named_equipment.count(b), 25);
    assert_eq!(q.equipment[0], 2 * INF_NEED, "the queue entry's total never changes");
    // No policy at all: nothing happens.
    aoww_core::sim::equipment_refit::set_equipment_priority(&mut f.w, CountryId(c), inf, 0, &[], &[], false, false).unwrap();
    let snapshot = q.named_equipment.clone();
    upgrade_training_equipment(&mut f.w, c as usize, &mut q);
    assert_eq!(q.named_equipment, snapshot);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn training_upgrade_with_a_missing_template_does_nothing() {
    let mut f = fixture();
    let mut q = queued(99, [0; KINDS], EquipmentLots::default());
    let before = aoww_core::sim::world_day::checksum(&f.w);
    upgrade_training_equipment(&mut f.w, f.c as usize, &mut q);
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
}

// ---- armour queue reconciliation ----------------------------------------------------------

#[test]
fn armor_queue_reconciliation_keeps_named_models_and_fills_the_family_need() {
    let mut f = fixture();
    let [t1, t2] = f.tanks;
    let (c, armor) = (f.c, f.armor);
    f.stock(t2, 40);
    let mut eq = [0; KINDS];
    eq[3] = 30;
    let mut q = queued(armor, eq, lots(&[(t1, 30)]));
    replenish_training_armor(&mut f.w, c as usize, &mut q).unwrap();
    assert_eq!(q.equipment[3], TANK_NEED);
    assert_eq!((q.named_equipment.count(t1), q.named_equipment.count(t2)), (30, 20), "kept 30, drew the missing 20");
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(t2), 20);
    assert_eq!(f.w.equipment.stockpiles[c as usize][3], 20);
    let before = aoww_core::sim::world_day::checksum(&f.w);
    replenish_training_armor(&mut f.w, c as usize, &mut q).unwrap();
    assert_eq!(q.equipment[3], TANK_NEED, "a second pass is idempotent");
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn armor_queue_reconciliation_rejects_unknown_templates_and_models() {
    let mut f = fixture();
    let mut q = queued(99, [0; KINDS], EquipmentLots::default());
    assert!(replenish_training_armor(&mut f.w, f.c as usize, &mut q).is_err());
    let mut q = queued(f.armor, [0; KINDS], lots(&[(424_242, 5)]));
    assert!(replenish_training_armor(&mut f.w, f.c as usize, &mut q).is_err());
}

// ---- pure helpers -------------------------------------------------------------------------

fn pools(stock: [i64; KINDS]) -> ([i64; KINDS], [i64; KINDS], EquipmentLots, EquipmentLots) {
    (stock, [0; KINDS], EquipmentLots::default(), EquipmentLots::default())
}

#[test]
fn draw_model_takes_domestic_before_captured_and_respects_foreign_permission() {
    let (mut stock, mut cap, mut named, mut foreign) = pools([0; KINDS]);
    stock[0] = 30;
    cap[0] = 40;
    named.0.insert(7, 30);
    foreign.0.insert(7, 40);
    let (n, got) = draw_model(&mut stock, &mut cap, &mut named, &mut foreign, 0, 50, true, 7);
    assert_eq!((n, got.count(7), stock[0], cap[0]), (50, 50, 0, 20), "domestic 30 first, then 20 captured");
    assert_eq!((named.count(7), foreign.count(7)), (0, 20));
    assert!(!named.0.contains_key(&7), "an emptied lot is removed, not left at zero");
    let (n, _) = draw_model(&mut stock, &mut cap, &mut named, &mut foreign, 0, 50, false, 7);
    assert_eq!(n, 0, "captured equipment needs permission");
    let (n, _) = draw_model(&mut stock, &mut cap, &mut named, &mut foreign, 0, 5, true, 7);
    assert_eq!((n, cap[0], foreign.count(7)), (5, 15, 15));
}

#[test]
fn draw_model_is_limited_by_the_category_total() {
    let (mut stock, mut cap, mut named, mut foreign) = pools([0; KINDS]);
    stock[0] = 10;
    named.0.insert(7, 30); // lots larger than the ledger total (inconsistent input)
    let (n, _) = draw_model(&mut stock, &mut cap, &mut named, &mut foreign, 0, 50, true, 7);
    assert_eq!((n, stock[0], named.count(7)), (10, 0, 20), "never more than the national total");
    let (n, _) = draw_model(&mut stock, &mut cap, &mut named, &mut foreign, 0, -5, true, 7);
    assert_eq!(n, 0);
}

#[test]
fn draw_in_order_stops_when_the_want_is_met() {
    let (mut stock, mut cap, mut named, mut foreign) = pools([0; KINDS]);
    stock[0] = 60;
    named.0.insert(1, 20);
    named.0.insert(2, 20);
    named.0.insert(3, 20);
    let (n, got) = draw_in_order(&mut stock, &mut cap, &mut named, &mut foreign, 0, 30, false, &[3, 1, 2]);
    assert_eq!((n, got.count(3), got.count(1), got.count(2)), (30, 20, 10, 0));
    assert_eq!((named.count(2), named.count(1), stock[0]), (20, 10, 30));
}

#[test]
fn draw_preferred_falls_back_to_other_stock_after_the_preferred_models() {
    let (mut stock, mut cap, mut named, mut foreign) = pools([0; KINDS]);
    stock[0] = 100; // 20 named of model 1, 80 anonymous
    named.0.insert(1, 20);
    let kinds = std::collections::BTreeMap::from([(1u32, 0usize)]);
    let (n, got) = draw_preferred(&mut stock, &mut cap, &mut named, &mut foreign, &kinds, 0, 50, false, &[1]);
    assert_eq!((n, got.count(1), stock[0]), (50, 20, 50), "the 20 preferred plus 30 other pieces");
}

#[test]
fn available_counts_allowed_models_and_strict_lists() {
    let kinds = std::collections::BTreeMap::from([(1u32, 0usize), (2, 0)]);
    let stock = {
        let mut s = [0; KINDS];
        s[0] = 100;
        s
    };
    let cap = {
        let mut s = [0; KINDS];
        s[0] = 40;
        s
    };
    let named = lots(&[(1, 30), (2, 50)]);
    let foreign = lots(&[(1, 40)]);
    let all = std::collections::BTreeSet::from([1, 2]);
    let only_one = std::collections::BTreeSet::from([1]);
    assert_eq!(available(&stock, &cap, &named, &foreign, &kinds, 0, false, &all, None), 100);
    assert_eq!(available(&stock, &cap, &named, &foreign, &kinds, 0, true, &all, None), 140);
    assert_eq!(available(&stock, &cap, &named, &foreign, &kinds, 0, false, &only_one, None), 50, "model 2's 50 are excluded");
    assert_eq!(available(&stock, &cap, &named, &foreign, &kinds, 0, true, &only_one, None), 90);
    let strict = EquipmentPolicy { design: 1, strict: true, ..Default::default() };
    assert_eq!(available(&stock, &cap, &named, &foreign, &kinds, 0, false, &all, Some(&strict)), 30);
    assert_eq!(available(&stock, &cap, &named, &foreign, &kinds, 0, true, &all, Some(&strict)), 70);
    let lax = EquipmentPolicy { design: 1, strict: false, ..Default::default() };
    assert_eq!(available(&stock, &cap, &named, &foreign, &kinds, 0, false, &all, Some(&lax)), 100);
    let tiny = {
        let mut s = [0; KINDS];
        s[0] = 10;
        s
    };
    assert_eq!(available(&tiny, &cap, &named, &foreign, &kinds, 0, false, &all, Some(&strict)), 10, "never above the ledger total");
}

#[test]
fn draw_eligible_hides_disallowed_models_and_restores_them() {
    let (mut stock, mut cap, mut named, mut foreign) = pools([0; KINDS]);
    stock[0] = 100;
    named.0.insert(1, 50);
    named.0.insert(2, 50);
    let kinds = std::collections::BTreeMap::from([(1u32, 0usize), (2, 0)]);
    let allowed = std::collections::BTreeSet::from([1]);
    let (n, got) = draw_eligible(&mut stock, &mut cap, &mut named, &mut foreign, &kinds, 0, 80, false, &[], false, &allowed);
    assert_eq!((n, got.count(1), got.count(2)), (50, 50, 0));
    assert_eq!((stock[0], named.count(2), named.count(1)), (50, 50, 0), "model 2 is back where it was");
    // The preference list is filtered by the allowed set too.
    let (mut stock, mut cap, mut named, mut foreign) = pools([0; KINDS]);
    stock[0] = 100;
    named.0.insert(1, 50);
    named.0.insert(2, 50);
    let (n, got) = draw_eligible(&mut stock, &mut cap, &mut named, &mut foreign, &kinds, 0, 80, false, &[2, 1], true, &allowed);
    assert_eq!((n, got.count(1), got.count(2)), (50, 50, 0), "strict: model 2 is listed but not allowed");
}

#[test]
fn refund_returns_models_to_their_owners_pool_and_rejects_inconsistent_holdings() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let foreign = f.foreign_rifle();
    let kinds = named_equipment_kinds(&f.w);
    let own: Vec<_> = f.w.equipment.equipment_designs[f.c as usize].clone();
    let (mut stock, mut cap, mut named, mut fnamed) = pools([0; KINDS]);
    let mut held = [0; KINDS];
    held[0] = 100;
    let mut l = lots(&[(a, 40), (foreign, 30)]);
    let excess = {
        let mut e = [0; KINDS];
        e[0] = 90;
        e
    };
    refund(&mut stock, &mut cap, &mut named, &mut fnamed, &kinds, &own, &mut l, &held, &excess).unwrap();
    // 100 held = 70 named + 30 anonymous. Of 90 returned: 30 anonymous, then named by id.
    assert_eq!(stock[0], 30 + 40, "30 anonymous plus the domestic model");
    assert_eq!(cap[0], 20, "the foreign model went to the captured pool");
    assert_eq!((named.count(a), fnamed.count(foreign)), (40, 20));
    assert_eq!(l.count(a) + l.count(foreign), 10, "what was not returned stays with the holder");
    // More excess than held cannot be returned.
    let (mut stock, mut cap, mut named, mut fnamed) = pools([0; KINDS]);
    let mut l = lots(&[(a, 10)]);
    let mut held = [0; KINDS];
    held[0] = 10;
    let mut excess = [0; KINDS];
    excess[0] = 11;
    assert!(refund(&mut stock, &mut cap, &mut named, &mut fnamed, &kinds, &own, &mut l, &held, &excess).is_err());
}

#[test]
fn refund_refuses_to_overflow_a_stockpile() {
    let f = fixture();
    let [a, _, _] = f.rifles;
    let kinds = named_equipment_kinds(&f.w);
    let own: Vec<_> = f.w.equipment.equipment_designs[f.c as usize].clone();
    let (mut stock, mut cap, mut named, mut fnamed) = pools([0; KINDS]);
    stock[0] = i64::MAX;
    let mut l = lots(&[(a, 5)]);
    let mut held = [0; KINDS];
    held[0] = 5;
    assert_eq!(
        refund(&mut stock, &mut cap, &mut named, &mut fnamed, &kinds, &own, &mut l, &held, &held),
        Err("stock capacity exceeded".into())
    );
}

#[test]
fn subtract_refit_lots_removes_kept_counts_and_drops_empty_entries() {
    let mut held = lots(&[(1, 10), (2, 5)]);
    subtract_refit_lots(&mut held, &lots(&[(1, 10), (2, 2)])).unwrap();
    assert_eq!(held.0.get(&1), None, "fully kept: the entry disappears");
    assert_eq!(held.0.get(&2), Some(&3));
    let mut held = lots(&[(1, 10)]);
    assert!(subtract_refit_lots(&mut held, &lots(&[(9, 1)])).is_err(), "kept lot that was never held");
}

#[test]
fn refit_requirements_scale_with_strength_and_use_family_needs_for_armour() {
    let f = fixture();
    let t = &f.w.training_state.templates[f.c as usize];
    let units = &f.w.st.unit_data;
    assert_eq!(refit_requirements(&t[f.inf as usize], units, FULL)[0], 2 * INF_NEED);
    assert_eq!(refit_requirements(&t[f.inf as usize], units, 500)[0], INF_NEED);
    assert_eq!(refit_requirements(&t[f.inf as usize], units, 333)[0], 2 * INF_NEED * 333 / 1000);
    assert_eq!(refit_requirements(&t[f.armor as usize], units, 500)[3], TANK_NEED / 2);
    assert_eq!(refit_requirements(&t[f.armor as usize], units, 500)[0], 0);
}

#[test]
fn refit_personnel_projection_matches_the_conversion() {
    let mut f = fixture();
    let id = f.division(f.inf);
    let d = *f.w.divisions.iter().find(|d| d.id == id).unwrap();
    let t = &f.w.training_state.templates[f.c as usize];
    let (inf, armor) = (&t[f.inf as usize], &t[f.armor as usize]);
    assert_eq!(aoww_core::sim::equipment_refit::division_refit_personnel(&f.w, &d, armor, inf), Some((500, 1000, 0)));
    assert_eq!(aoww_core::sim::equipment_refit::division_refit_personnel(&f.w, &d, inf, armor), Some((FULL, 1000, 1000)));
    assert_eq!(aoww_core::sim::equipment_refit::division_refit_personnel(&f.w, &d, inf, inf), Some((FULL, 2000, 0)));
    assert_eq!(aoww_core::sim::equipment_refit::division_refit_experience_retention(&f.w, inf, inf), 1.0);
    assert_eq!(aoww_core::sim::equipment_refit::division_refit_experience_retention(&f.w, armor, inf), 0.5);
}

#[test]
fn armor_queue_reconciliation_replaces_anonymous_pieces_with_named_ones() {
    let mut f = fixture();
    let [t1, _] = f.tanks;
    let (c, armor) = (f.c, f.armor);
    f.stock(t1, 50);
    let mut eq = [0; KINDS];
    eq[3] = 30;
    let mut q = queued(armor, eq, EquipmentLots::default());
    replenish_training_armor(&mut f.w, c as usize, &mut q).unwrap();
    // Anonymous pieces cannot prove a family: all 30 go back and the whole need is drawn by model.
    assert_eq!((q.equipment[3], q.named_equipment.count(t1)), (TANK_NEED, TANK_NEED));
    assert_eq!(f.w.equipment.stockpiles[c as usize][3], 30, "the anonymous 30 now sit in the national stock");
    assert_eq!(f.w.equipment.named_inventory.stock[c as usize].count(t1), 0);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn a_division_listed_twice_is_converted_once() {
    let mut f = fixture();
    let [tank, _] = f.tanks;
    let (c, inf, armor) = (f.c, f.inf, f.armor);
    f.stock(tank, 100);
    let id = f.division(inf);
    let mp = f.w.pools.manpower[c as usize];
    aoww_core::sim::equipment_refit::convert_divisions(&mut f.w, CountryId(c), armor, &[id, id, id]).unwrap();
    assert_eq!(f.w.pools.manpower[c as usize], mp + 1000, "the men are returned once");
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots.count(tank), TANK_NEED);
    assert_eq!(f.w.divisions.iter().find(|d| d.id == id).unwrap().template_id, armor);
}

#[test]
fn subtract_refit_lots_retains_only_the_remaining_origin_counts() {
    let mut held = lots(&[(1, 10)]);
    held.1.insert((1, 2), 4);
    held.1.insert((1, 3), 6);
    let mut kept = lots(&[(1, 7)]);
    kept.1.insert((1, 2), 4);
    kept.1.insert((1, 3), 3);
    subtract_refit_lots(&mut held, &kept).unwrap();
    assert_eq!(held.0, lots(&[(1, 3)]).0);
    assert_eq!(held.1, [((1, 3), 3)].into());
}
