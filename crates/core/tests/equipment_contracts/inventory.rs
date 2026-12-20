//! Data-free rules of `equipment_inventory.rs`: named lots are always a subset of the category
//! totals, drawn anonymous-first, split and inherited with their owners, and validated as a whole.
use super::fixture::{Fixture, INF_NEED, TANK_NEED, fixture};
use aoww_core::sim::CountryId;
use aoww_core::sim::equipment_inventory::clear_equipment_lot_origins_country;
use aoww_core::sim::equipment_inventory::clear_named_garrison_country;
use aoww_core::sim::equipment_inventory::draw_equipment_named;
use aoww_core::sim::equipment_inventory::equipment_design_index;
use aoww_core::sim::equipment_inventory::equipment_lot_origins_valid;
use aoww_core::sim::equipment_inventory::full_world_batch_properties_valid;
use aoww_core::sim::equipment_inventory::inherit_named_equipment_from;
use aoww_core::sim::equipment_inventory::named_equipment_kinds;
use aoww_core::sim::equipment_inventory::split_named_equipment_to;
use aoww_core::sim::equipment_inventory::{AssignedEquipment, EquipmentLots, draw_tracked};
use aoww_core::sim::{FULL, Training};
use aoww_core::sim::{KINDS, World};
use std::collections::BTreeMap;

fn lots(entries: &[(u32, i64)]) -> EquipmentLots {
    let mut l = EquipmentLots::default();
    for &(id, n) in entries {
        l.0.insert(id, n);
    }
    l
}

// ---- draw_tracked / draw_equipment_named ---------------------------------------------------

/// 30 named of `a` inside a stock of 100 (70 anonymous), plus 25 named of `foreign` inside 40
/// captured pieces (15 anonymous).
struct Pools {
    stock: [i64; KINDS],
    captured: [i64; KINDS],
    named: EquipmentLots,
    foreign: EquipmentLots,
    kinds: BTreeMap<u32, usize>,
}

fn pools(f: &mut Fixture) -> (Pools, u32, u32) {
    let [a, _, _] = f.rifles;
    let foreign = f.foreign_rifle();
    let mut stock = [0; KINDS];
    stock[0] = 100;
    let mut captured = [0; KINDS];
    captured[0] = 40;
    let p = Pools { stock, captured, named: lots(&[(a, 30)]), foreign: lots(&[(foreign, 25)]), kinds: named_equipment_kinds(&f.w) };
    (p, a, foreign)
}

#[test]
fn drawing_takes_anonymous_pieces_first_then_named_models() {
    let mut f = fixture();
    let (mut p, a, _) = pools(&mut f);
    let (n, got) = draw_tracked(&mut p.stock, &mut p.captured, &mut p.named, &mut p.foreign, &p.kinds, 0, 50, false);
    assert_eq!((n, got.count(a), p.stock[0], p.named.count(a)), (50, 0, 50, 30), "50 of the 70 anonymous pieces");
    let (n, got) = draw_tracked(&mut p.stock, &mut p.captured, &mut p.named, &mut p.foreign, &p.kinds, 0, 40, false);
    assert_eq!((n, got.count(a), p.stock[0], p.named.count(a)), (40, 20, 10, 10), "20 anonymous left, then 20 named");
    assert_eq!(p.captured[0], 40, "captured stock needs permission");
    let (n, got) = draw_tracked(&mut p.stock, &mut p.captured, &mut p.named, &mut p.foreign, &p.kinds, 0, 100, false);
    assert_eq!((n, got.count(a), p.stock[0], p.named.count(a)), (10, 10, 0, 0));
    assert!(!p.named.0.contains_key(&a), "an emptied lot is dropped");
}

#[test]
fn drawing_with_permission_continues_into_captured_stock_with_the_same_rule() {
    let mut f = fixture();
    let (mut p, a, foreign) = pools(&mut f);
    let (n, got) = draw_tracked(&mut p.stock, &mut p.captured, &mut p.named, &mut p.foreign, &p.kinds, 0, 130, true);
    // The domestic 100 go first (70 anonymous + 30 named), then 30 captured: 15 anonymous + 15 named.
    assert_eq!((n, got.count(a), got.count(foreign)), (130, 30, 15));
    assert_eq!((p.stock[0], p.captured[0], p.foreign.count(foreign)), (0, 10, 10));
    let (n, _) = draw_tracked(&mut p.stock, &mut p.captured, &mut p.named, &mut p.foreign, &p.kinds, 0, 100, false);
    assert_eq!(n, 0, "captured stock is out of reach again");
}

#[test]
fn drawing_only_touches_the_requested_category() {
    let mut f = fixture();
    let (mut p, a, _) = pools(&mut f);
    p.stock[3] = 77;
    let (n, got) = draw_tracked(&mut p.stock, &mut p.captured, &mut p.named, &mut p.foreign, &p.kinds, 3, 500, true);
    assert_eq!((n, got.0.len()), (77, 0));
    assert_eq!((p.stock[0], p.named.count(a)), (100, 30));
}

#[test]
fn draw_equipment_named_uses_the_plain_draw_when_no_model_is_stocked() {
    let mut f = fixture();
    let c = f.c as usize;
    f.w.equipment.stockpiles[c][0] = 100;
    f.w.equipment.captured[c][0] = 10;
    let (n, got) = draw_equipment_named(&mut f.w, c, 0, 105, true);
    assert_eq!((n, got.is_empty()), (105, true));
    assert_eq!((f.w.equipment.stockpiles[c][0], f.w.equipment.captured[c][0]), (0, 5));
    assert_eq!(draw_equipment_named(&mut f.w, 99, 0, 5, true).0, 0, "unknown country");
    // With a named model in stock the lots follow the draw.
    let [a, _, _] = f.rifles;
    f.stock(a, 30);
    let (n, got) = draw_equipment_named(&mut f.w, c, 0, 20, false);
    assert_eq!((n, got.count(a)), (20, 20));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

// ---- change_named_stock ---------------------------------------------------------------------

#[test]
fn named_stock_changes_move_the_lot_and_the_category_total_together() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    let [tank, _] = f.tanks;
    let c = f.c as usize;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut f.w,
        CountryId(f.c),
        CountryId(f.c),
        "infantry_equipment_1",
        "Rifle A",
        10,
    )
    .unwrap();
    assert_eq!((f.w.equipment.stockpiles[c][0], f.w.equipment.named_inventory.stock[c].count(a)), (10, 10));
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut f.w,
        CountryId(f.c),
        CountryId(f.c),
        "infantry_equipment_1",
        "Rifle A",
        -4,
    )
    .unwrap();
    assert_eq!((f.w.equipment.stockpiles[c][0], f.w.equipment.named_inventory.stock[c].count(a)), (6, 6));
    // Removing more than the model holds takes only the model's pieces, never anonymous ones.
    f.w.equipment.stockpiles[c][0] += 50;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut f.w,
        CountryId(f.c),
        CountryId(f.c),
        "infantry_equipment_1",
        "Rifle A",
        -100,
    )
    .unwrap();
    assert_eq!((f.w.equipment.stockpiles[c][0], f.w.equipment.named_inventory.stock[c].count(a)), (50, 0));
    assert!(!f.w.equipment.named_inventory.stock[c].0.contains_key(&a), "an emptied lot disappears");
    aoww_core::sim::equipment_inventory::change_named_stock(&mut f.w, CountryId(f.c), CountryId(f.c), "light_tank_chassis_1", "Tank A", 7)
        .unwrap();
    assert_eq!((f.w.equipment.stockpiles[c][3], f.w.equipment.named_inventory.stock[c].count(tank)), (7, 7), "tanks use slot 3");
    assert_eq!(f.w.equipment.named_inventory.stock[c].count(b), 0);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn named_stock_additions_saturate_and_removals_never_go_below_zero() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let c = f.c as usize;
    f.w.equipment.stockpiles[c][0] = i64::MAX - 3;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut f.w,
        CountryId(f.c),
        CountryId(f.c),
        "infantry_equipment_1",
        "Rifle A",
        10,
    )
    .unwrap();
    assert_eq!(f.w.equipment.stockpiles[c][0], i64::MAX, "only the room that exists is added");
    assert_eq!(f.w.equipment.named_inventory.stock[c].count(a), 3);
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut f.w,
        CountryId(f.c),
        CountryId(f.c),
        "infantry_equipment_1",
        "Rifle A",
        i64::MIN,
    )
    .unwrap();
    assert_eq!(f.w.equipment.named_inventory.stock[c].count(a), 0);
    assert_eq!(f.w.equipment.stockpiles[c][0], i64::MAX - 3);
}

#[test]
fn named_stock_changes_reject_unknown_retired_and_misnamed_designs() {
    let mut f = fixture();
    let c = f.c;
    assert!(
        aoww_core::sim::equipment_inventory::change_named_stock(
            &mut f.w,
            CountryId(c),
            CountryId(c),
            "infantry_equipment_1",
            "Nobody's rifle",
            1
        )
        .is_err()
    );
    assert!(
        aoww_core::sim::equipment_inventory::change_named_stock(&mut f.w, CountryId(c), CountryId(c), "light_tank_chassis_1", "Rifle A", 1)
            .is_err(),
        "right name, wrong equipment"
    );
    assert!(
        aoww_core::sim::equipment_inventory::change_named_stock(&mut f.w, CountryId(c), CountryId(1), "infantry_equipment_1", "Rifle A", 1)
            .is_err(),
        "another country's catalog has no such design"
    );
    assert!(
        aoww_core::sim::equipment_inventory::change_named_stock(
            &mut f.w,
            CountryId(99),
            CountryId(c),
            "infantry_equipment_1",
            "Rifle A",
            1
        )
        .is_err(),
        "invalid stock owner"
    );
    f.w.equipment.equipment_designs[c as usize].iter_mut().find(|d| d.name == "Rifle B").unwrap().retired = true;
    assert!(
        aoww_core::sim::equipment_inventory::change_named_stock(&mut f.w, CountryId(c), CountryId(c), "infantry_equipment_1", "Rifle B", 1)
            .is_err(),
        "retired designs cannot be stocked"
    );
    assert!(f.w.equipment.stockpiles[c as usize].iter().all(|&n| n == 0));
}

#[test]
fn a_design_of_one_country_can_be_stocked_by_another() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    f.w.equipment.stockpiles[1][0] = 0;
    aoww_core::sim::equipment_inventory::change_named_stock(&mut f.w, CountryId(1), CountryId(f.c), "infantry_equipment_1", "Rifle A", 12)
        .unwrap();
    assert_eq!((f.w.equipment.stockpiles[1][0], f.w.equipment.named_inventory.stock[1].count(a)), (12, 12));
    assert_eq!(f.w.equipment.named_inventory.stock[f.c as usize].count(a), 0);
}

// ---- design lookups ---------------------------------------------------------------------------

#[test]
fn design_lookup_finds_any_country_and_the_index_keeps_the_first_of_duplicate_ids() {
    let mut f = fixture();
    let foreign = f.foreign_rifle();
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&f.w, foreign).unwrap().name, "Foreign rifle");
    assert!(aoww_core::sim::equipment_inventory::equipment_design_any(&f.w, 0xDEAD_BEEF).is_none());
    let [a, _, _] = f.rifles;
    let index = equipment_design_index(&f.w);
    assert_eq!(index.len(), f.w.equipment.equipment_designs.iter().map(Vec::len).sum::<usize>());
    assert_eq!(index[&a].name, "Rifle A");
    // A later duplicate id must not replace the first entry (the lookup rule is "first design wins").
    let mut dup = f.w.equipment.equipment_designs[0][0].clone();
    dup.name = "Duplicate".into();
    f.w.equipment.equipment_designs[1].push(dup);
    let first_id = f.w.equipment.equipment_designs[0][0].id;
    assert_eq!(equipment_design_index(&f.w)[&first_id].name, f.w.equipment.equipment_designs[0][0].name);
    assert_eq!(
        aoww_core::sim::equipment_inventory::equipment_design_any(&f.w, first_id).unwrap().name,
        f.w.equipment.equipment_designs[0][0].name
    );
    let kinds = named_equipment_kinds(&f.w);
    assert_eq!(kinds[&a], 0);
    assert_eq!(kinds[&f.tanks[0]], 3);
}

// ---- assignments to divisions -------------------------------------------------------------------

#[test]
fn assigning_equipment_merges_lots_and_tracks_the_latest_strength() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    let id = f.division(f.inf);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, EquipmentLots::default());
    assert!(f.w.equipment.named_inventory.divisions.is_empty(), "nothing to record for an empty issue");
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 120)]));
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, 800, lots(&[(a, 30), (b, 50)]));
    let issued = &f.w.equipment.named_inventory.divisions[&id];
    assert_eq!((issued.division, issued.strength), (id, 800));
    assert_eq!((issued.lots.count(a), issued.lots.count(b)), (150, 50));
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, 700, EquipmentLots::default());
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].strength, 700, "an existing assignment still follows strength");
}

#[test]
fn reconciliation_scales_issued_lots_down_with_casualties_but_never_up() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let id = f.division(f.inf);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 2 * INF_NEED)]));
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 500;
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut f.w);
    let issued = &f.w.equipment.named_inventory.divisions[&id];
    assert_eq!((issued.strength, issued.lots.count(a)), (500, INF_NEED));
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 800;
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut f.w);
    let issued = &f.w.equipment.named_inventory.divisions[&id];
    assert_eq!((issued.strength, issued.lots.count(a)), (800, INF_NEED), "recovery does not conjure equipment");
    f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 10;
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut f.w);
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots.count(a), INF_NEED * 10 / 800, "proportional, rounding down");
}

#[test]
fn reconciliation_drops_assignments_of_dead_or_emptied_divisions() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let (alive, dead, shot) = (f.division(f.inf), f.division(f.inf), f.division(f.inf));
    for id in [alive, dead, shot] {
        aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 10)]));
    }
    f.w.divisions.retain(|d| d.id != dead);
    f.w.divisions.iter_mut().find(|d| d.id == shot).unwrap().strength = 0;
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut f.w);
    assert_eq!(f.w.equipment.named_inventory.divisions.keys().copied().collect::<Vec<_>>(), vec![alive]);
    // Nothing assigned: the call is a no-op.
    f.w.equipment.named_inventory.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut f.w);
}

// ---- splitting and inheriting named stock ----------------------------------------------------------

#[test]
fn a_rebel_receives_its_share_of_each_models_stock_by_model_id() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    f.stock(a, 60);
    f.stock(b, 40);
    let (p, r) = (f.c, 1u16);
    // The aggregate move (100 of 100 rifles... here 50) decides the bound; the named split follows `share`.
    let mut moved = [0; KINDS];
    moved[0] = 50;
    f.w.equipment.stockpiles[p as usize][0] -= 50;
    f.w.equipment.stockpiles[r as usize][0] += 50;
    split_named_equipment_to(&mut f.w, p, r, 0.5, &moved, &[0; KINDS]);
    let (np, nr) = (&f.w.equipment.named_inventory.stock[p as usize], &f.w.equipment.named_inventory.stock[r as usize]);
    assert_eq!((np.count(a), nr.count(a)), (30, 30));
    assert_eq!((np.count(b), nr.count(b)), (20, 20));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
    // Captured stock is split by the same rule, independently.
    let foreign = f.foreign_rifle();
    f.w.equipment.captured[p as usize][0] = 20;
    f.w.equipment.named_inventory.captured[p as usize].0.insert(foreign, 20);
    f.w.equipment.captured[p as usize][0] -= 10;
    f.w.equipment.captured[r as usize][0] += 10;
    let mut moved_cap = [0; KINDS];
    moved_cap[0] = 10;
    split_named_equipment_to(&mut f.w, p, r, 0.5, &[0; KINDS], &moved_cap);
    assert_eq!(f.w.equipment.named_inventory.captured[p as usize].count(foreign), 10);
    assert_eq!(f.w.equipment.named_inventory.captured[r as usize].count(foreign), 10);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn a_split_never_moves_more_named_pieces_than_the_aggregate_moved() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    f.stock(a, 100);
    let (p, r) = (f.c, 1u16);
    let mut moved = [0; KINDS];
    moved[0] = 10;
    f.w.equipment.stockpiles[p as usize][0] -= 10;
    f.w.equipment.stockpiles[r as usize][0] += 10;
    split_named_equipment_to(&mut f.w, p, r, 1.0, &moved, &[0; KINDS]);
    assert_eq!(f.w.equipment.named_inventory.stock[r as usize].count(a), 10, "bounded by what the totals moved");
    assert_eq!(f.w.equipment.named_inventory.stock[p as usize].count(a), 90);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

#[test]
fn the_winner_inherits_the_losers_unissued_named_stock() {
    let mut f = fixture();
    let [a, b, _] = f.rifles;
    let foreign = f.foreign_rifle();
    f.stock(a, 30);
    aoww_core::sim::equipment_inventory::change_named_stock(&mut f.w, CountryId(1), CountryId(f.c), "infantry_equipment_1", "Rifle B", 20)
        .unwrap();
    f.w.equipment.captured[1][0] = 5;
    f.w.equipment.named_inventory.captured[1].0.insert(foreign, 5);
    inherit_named_equipment_from(&mut f.w, f.c, 1);
    let own = &f.w.equipment.named_inventory.stock[f.c as usize];
    assert_eq!((own.count(a), own.count(b)), (30, 20));
    assert!(f.w.equipment.named_inventory.stock[1].is_empty());
    assert_eq!(f.w.equipment.named_inventory.captured[f.c as usize].count(foreign), 5);
    assert!(f.w.equipment.named_inventory.captured[1].is_empty());
    inherit_named_equipment_from(&mut f.w, f.c, 99); // an unknown loser is ignored
}

// ---- origins and garrisons -----------------------------------------------------------------------

#[test]
fn clearing_a_senders_origin_forgets_the_label_everywhere_but_keeps_the_pieces() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let id = f.division(f.inf);
    f.stock(a, 10);
    f.w.equipment.named_inventory.stock[f.c as usize].1.insert((a, 1), 4);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, 6)]));
    f.w.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots.1.insert((a, 1), 2);
    f.w.equipment.named_inventory.garrisons[f.c as usize].0.insert(a, 1);
    f.w.equipment.named_inventory.garrisons[f.c as usize].1.insert((a, 1), 1);
    f.w.training_state.training[f.c as usize].push(Training {
        named_equipment: EquipmentLots(BTreeMap::from([(a, 3)]), BTreeMap::from([((a, 1), 3)]), Default::default()),
        ..Default::default()
    });
    assert!(equipment_lot_origins_valid(&f.w));
    clear_equipment_lot_origins_country(&mut f.w, CountryId(1));
    assert!(f.w.equipment.named_inventory.stock[f.c as usize].1.is_empty());
    assert!(f.w.equipment.named_inventory.divisions[&id].lots.1.is_empty());
    assert!(f.w.equipment.named_inventory.garrisons[f.c as usize].1.is_empty());
    assert!(f.w.training_state.training[f.c as usize][0].named_equipment.1.is_empty());
    assert_eq!(f.w.equipment.named_inventory.stock[f.c as usize].count(a), 10, "the pieces stay");
    assert_eq!(f.w.equipment.named_inventory.divisions[&id].lots.count(a), 6);
    // Another country's label is not cleared.
    f.w.equipment.named_inventory.stock[f.c as usize].1.insert((a, 0), 4);
    clear_equipment_lot_origins_country(&mut f.w, CountryId(1));
    assert_eq!(f.w.equipment.named_inventory.stock[f.c as usize].1.get(&(a, 0)), Some(&4));
}

#[test]
fn origin_validity_rejects_labels_that_exceed_the_lot_or_name_no_country() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    f.stock(a, 10);
    let c = f.c as usize;
    assert!(equipment_lot_origins_valid(&f.w));
    f.w.equipment.named_inventory.stock[c].1.insert((a, 1), 11);
    assert!(!equipment_lot_origins_valid(&f.w), "more labelled pieces than pieces");
    f.w.equipment.named_inventory.stock[c].1.insert((a, 1), 10);
    assert!(equipment_lot_origins_valid(&f.w));
    f.w.equipment.named_inventory.stock[c].1.insert((a, 77), 1);
    assert!(!equipment_lot_origins_valid(&f.w), "a label for a country that does not exist");
    f.w.equipment.named_inventory.stock[c].1.remove(&(a, 77));
    f.w.equipment.named_inventory.captured[c].0.insert(a, 1);
    f.w.equipment.named_inventory.captured[c].1.insert((a, 1), 2);
    assert!(!equipment_lot_origins_valid(&f.w), "captured pool is checked too");
}

#[test]
fn clearing_a_garrison_empties_only_that_countrys_garrison_lots() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    f.w.equipment.named_inventory.garrisons[0].0.insert(a, 5);
    f.w.equipment.named_inventory.garrisons[1].0.insert(a, 7);
    clear_named_garrison_country(&mut f.w, 0);
    assert!(f.w.equipment.named_inventory.garrisons[0].is_empty());
    assert_eq!(f.w.equipment.named_inventory.garrisons[1].count(a), 7);
    clear_named_garrison_country(&mut f.w, 99);
}

// ---- whole-world validity -----------------------------------------------------------------------

#[test]
fn named_inventory_validity_requires_lots_to_be_subsets_of_their_totals() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let c = f.c as usize;
    f.stock(a, 10);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
    for (what, corrupt) in [
        (
            "named stock above the total",
            Box::new(|w: &mut World, a: u32| w.equipment.named_inventory.stock[0].0.insert(a, 11).map(|_| ()).unwrap_or(()))
                as Box<dyn Fn(&mut World, u32)>,
        ),
        (
            "a non-positive lot",
            Box::new(|w, a| {
                w.equipment.named_inventory.stock[0].0.insert(a, 0);
            }),
        ),
        (
            "a lot of an unknown model",
            Box::new(|w, _| {
                w.equipment.named_inventory.stock[0].0.insert(31_337, 1);
                w.equipment.stockpiles[0][0] += 1;
            }),
        ),
        (
            "captured above the total",
            Box::new(|w, a| {
                w.equipment.named_inventory.captured[0].0.insert(a, 1);
            }),
        ),
        (
            "garrison above the total",
            Box::new(|w, a| {
                w.equipment.named_inventory.garrisons[0].0.insert(a, 1);
            }),
        ),
        (
            "a training row above its equipment",
            Box::new(|w, a| {
                w.training_state.training[0].push(Training { named_equipment: lots(&[(a, 1)]), ..Default::default() });
            }),
        ),
        (
            "an assignment of no division",
            Box::new(|w, a| {
                w.equipment
                    .named_inventory
                    .divisions
                    .insert(9999, AssignedEquipment { division: 9999, strength: FULL, lots: lots(&[(a, 1)]) });
            }),
        ),
    ] {
        let mut broken = f.w.clone();
        corrupt(&mut broken, a);
        assert!(!aoww_core::sim::equipment_inventory::named_inventory_valid(&broken), "{what}");
        assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
    }
    let id = f.division(f.inf);
    for (what, entry) in [
        ("id mismatch", AssignedEquipment { division: id + 1, strength: FULL, lots: lots(&[(a, 1)]) }),
        ("zero strength", AssignedEquipment { division: id, strength: 0, lots: lots(&[(a, 1)]) }),
        ("over-full strength", AssignedEquipment { division: id, strength: FULL + 1, lots: lots(&[(a, 1)]) }),
        ("empty lots", AssignedEquipment { division: id, strength: FULL, lots: EquipmentLots::default() }),
    ] {
        let mut broken = f.w.clone();
        broken.equipment.named_inventory.divisions.insert(id, entry);
        assert!(!aoww_core::sim::equipment_inventory::named_inventory_valid(&broken), "{what}");
    }
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, INF_NEED)]));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
    // Per-country tables must be the same length as the country count.
    let mut short = f.w.clone();
    short.equipment.named_inventory.stock.pop();
    assert!(!aoww_core::sim::equipment_inventory::named_inventory_valid(&short));
    let _ = c;
}

#[test]
fn full_world_validation_checks_stock_training_and_issued_lots_against_their_totals() {
    let mut f = fixture();
    let [a, _, _] = f.rifles;
    let id = f.division(f.inf);
    f.stock(a, 10);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, id, FULL, lots(&[(a, INF_NEED)]));
    assert!(full_world_batch_properties_valid(&f.w));
    let mut stock = f.w.clone();
    stock.equipment.named_inventory.stock[0].0.insert(a, 11);
    assert!(!full_world_batch_properties_valid(&stock), "named stock above its total");
    let mut issued = f.w.clone();
    issued.equipment.named_inventory.divisions.get_mut(&id).unwrap().lots.0.insert(a, 2 * INF_NEED + 1);
    assert!(!full_world_batch_properties_valid(&issued), "more issued than the division holds");
    let mut gone = f.w.clone();
    gone.divisions.retain(|d| d.id != id);
    assert!(!full_world_batch_properties_valid(&gone), "an assignment of a division that no longer exists");
    let mut training = f.w.clone();
    training.training_state.training[0].push(Training { named_equipment: lots(&[(a, 5)]), equipment: [0; KINDS], ..Default::default() });
    assert!(!full_world_batch_properties_valid(&training), "queued lots above the queued equipment");
    training.training_state.training[0][0].equipment[0] = 5;
    assert!(full_world_batch_properties_valid(&training));
    let mut garrison = f.w.clone();
    garrison.equipment.named_inventory.garrisons[0].0.insert(a, 3);
    assert!(!full_world_batch_properties_valid(&garrison), "garrison lots above the garrison equipment");
    garrison.occupation.garrison_equipment[0][0] = 3;
    assert!(full_world_batch_properties_valid(&garrison));
    let mut origin = f.w.clone();
    origin.equipment.named_inventory.stock[0].1.insert((a, 55), 1);
    assert!(!full_world_batch_properties_valid(&origin), "origin label of a country that does not exist");
    let _ = TANK_NEED;
}
