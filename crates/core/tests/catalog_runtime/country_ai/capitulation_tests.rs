use crate::country_ai::train_spoils_shares;
use crate::sim::CountryId;
use crate::sim::NONE;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::country_ai::test_runtime::hand_over_capitulation_spoils;
use aoww_sim_ai::country_ai::capitulation::nearest_enemy_by_land;
use std::sync::Arc;

/// Three countries side by side on a 9x3 grid: A | B | C. B is the one
/// that has collapsed, with A and C as its enemies.
pub(super) fn three_countries() -> (World, [u16; 3]) {
    let data = crate::testkit::grid_data(9, 3, &["AAA", "BBB", "CCC"], 2, 2);
    let w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(9, 3, 0)), &data, WarMode::None, 1.0);
    let tag = |t: &str| data.tag(t).unwrap();
    (w, [tag("AAA"), tag("BBB"), tag("CCC")])
}

pub(super) fn province(x: usize, y: usize) -> usize {
    1 + y * 9 + x
}

pub(super) fn train_spoils_fixture(w: &mut World, owner: u16, n: i64) {
    use crate::sim::equipment_inventory::BatchModel;
    use crate::sim::equipment_inventory::EquipmentBatchKey;
    use crate::sim::equipment_inventory::EquipmentLots;
    use std::collections::BTreeMap;
    w.equipment.train_stockpiles.fill(0);
    w.logistics.train_inventory = vec![EquipmentLots::default(); w.st.n_countries];
    w.equipment.equipment_designs[owner as usize].push(crate::sim::equipment_designs::EquipmentDesign {
        id: 88,
        kind: Some(crate::sim::EquipmentType::Train),
        ..Default::default()
    });
    let lots = EquipmentLots(
        BTreeMap::from([(88, n)]),
        BTreeMap::from([((88, 0), n.min(6))]),
        BTreeMap::from([(EquipmentBatchKey { model: BatchModel::Named(88), origin: Some(0), reliability_delta_ppm: -100_000 }, n.min(4))]),
    );
    aoww_core::testkit::scenarios::put_train_stock(&mut *w, CountryId(owner), n, lots).unwrap();
}
#[test]
pub(super) fn capitulation_train_weighted_quotas_move_real_models_and_keep_original_remainder() {
    let (mut w, [a, b, c]) = three_countries();
    train_spoils_fixture(&mut w, b, 10);
    aoww_core::testkit::scenarios::add_train_stock(&mut w, CountryId(b), None, 5).unwrap();
    let mut taken = vec![0; w.st.n_countries];
    taken[a as usize] = 5;
    taken[c as usize] = 3;
    hand_over_capitulation_spoils(&mut w, b, &[a, c], &taken, a, 0.0, &Default::default(), [0; crate::sim::KINDS]);
    assert_eq!(
        (w.equipment.train_stockpiles[a as usize], w.equipment.train_stockpiles[b as usize], w.equipment.train_stockpiles[c as usize]),
        (10, 0, 5)
    );
    assert_eq!(
        (w.logistics.train_inventory[a as usize].count(88), w.logistics.train_inventory[c as usize].count(88)),
        (5, 5),
        "model draws do not floor each model independently"
    );
    assert_eq!(w.logistics.train_inventory.iter().map(|l| l.1.values().sum::<i64>()).sum::<i64>(), 6);
    assert_eq!(w.logistics.train_inventory.iter().map(|l| l.2.values().sum::<i64>()).sum::<i64>(), 4);
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
    let (mut w, [a, b, c]) = three_countries();
    train_spoils_fixture(&mut w, b, 11);
    let hoisted = vec![0; w.st.n_countries];
    hand_over_capitulation_spoils(&mut w, b, &[a, c], &hoisted, a, 0.5, &Default::default(), [0; crate::sim::KINDS]);
    assert_eq!(
        (w.equipment.train_stockpiles[a as usize], w.equipment.train_stockpiles[b as usize], w.equipment.train_stockpiles[c as usize]),
        (3, 5, 3)
    );
}
#[test]
pub(super) fn capitulation_train_full_recipient_keeps_overflow_at_source_and_no_enemy_discards_lost_subset() {
    let (mut w, [a, b, c]) = three_countries();
    train_spoils_fixture(&mut w, b, 11);
    w.equipment.train_stockpiles[c as usize] = i64::MAX;
    let hoisted = vec![0; w.st.n_countries];
    hand_over_capitulation_spoils(&mut w, b, &[a, c], &hoisted, a, 0.0, &Default::default(), [0; crate::sim::KINDS]);
    assert_eq!(
        (w.equipment.train_stockpiles[a as usize], w.equipment.train_stockpiles[b as usize], w.equipment.train_stockpiles[c as usize]),
        (6, 5, i64::MAX)
    );
    assert_eq!(w.logistics.train_inventory[b as usize].count(88), 5);
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
    let (mut w, [a, b, _]) = three_countries();
    train_spoils_fixture(&mut w, b, 11);
    let hoisted = vec![0; w.st.n_countries];
    hand_over_capitulation_spoils(&mut w, b, &[], &hoisted, a, 0.5, &Default::default(), [0; crate::sim::KINDS]);
    assert_eq!(w.equipment.train_stockpiles[b as usize], 5);
    assert_eq!(w.logistics.train_inventory[b as usize].count(88), 5);
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
}
#[test]
pub(super) fn capitulation_train_share_products_use_i128_and_winner_gets_exact_integer_remainder() {
    let shares = train_spoils_shares(i64::MAX, &[0, 1], &[u32::MAX, u32::MAX], 0);
    assert_eq!(shares.iter().map(|(_, n)| *n as i128).sum::<i128>(), i64::MAX as i128);
    assert_eq!(shares[0].1, shares[1].1 + 1);
    assert_eq!(train_spoils_shares(5, &[0, 1], &[0, 0], 1), vec![(0, 2), (1, 3)]);
}

#[test]
pub(super) fn a_country_squeezed_from_two_sides_is_split_where_the_armies_meet() {
    let (w, [a, b, c]) = three_countries();
    let mut taken = vec![0u32; w.st.n_countries];
    taken[a as usize] = 5;
    taken[c as usize] = 3;
    let label = nearest_enemy_by_land(&w, b, &[a, c], &taken);
    for y in 0..3 {
        assert_eq!(label[province(3, y)], a, "next to A");
        assert_eq!(label[province(5, y)], c, "next to C");
        // Level with both: the enemy that took more wins the tie.
        assert_eq!(label[province(4, y)], a, "the middle goes to the larger taker");
    }
    // What the enemies hold keeps its holder: not labelled for the partition.
    assert_eq!(label[province(0, 0)], NONE);
    assert_eq!(label[province(8, 2)], NONE);
    taken[a as usize] = 3;
    taken[c as usize] = 5;
    let label = nearest_enemy_by_land(&w, b, &[a, c], &taken);
    assert_eq!(label[province(4, 1)], c, "the tie follows whoever took more");
    assert_eq!(label[province(3, 1)], a);
    assert_eq!(label[province(5, 1)], c);
}

#[test]
pub(super) fn a_single_enemy_reaches_all_the_land_it_touches() {
    let (w, [a, b, _c]) = three_countries();
    let taken = vec![1u32; w.st.n_countries];
    let label = nearest_enemy_by_land(&w, b, &[a], &taken);
    // Every province of B is reachable from A's border through B's land.
    for y in 0..3 {
        for x in 3..6 {
            assert_eq!(label[province(x, y)], a);
        }
    }
}

#[test]
fn capitulation_stock_transfers_batch_properties_and_retains_the_kept_share() {
    use crate::sim::equipment_inventory::BatchModel;
    use crate::sim::equipment_inventory::EquipmentBatchKey;
    use crate::sim::equipment_inventory::full_world_batch_properties_valid;
    let (mut w, [a, b, c]) = three_countries();
    let key = EquipmentBatchKey { model: BatchModel::Anonymous(0), origin: Some(c), reliability_delta_ppm: 0 };
    w.equipment.stockpiles[b as usize][0] = 10;
    w.equipment.named_inventory.stock[b as usize].2.insert(key, 10);
    let taken = vec![0; w.st.n_countries];
    let mut discarded = w.clone();
    hand_over_capitulation_spoils(&mut w, b, &[a, c], &taken, a, 0.3, &Default::default(), [0; crate::sim::KINDS]);
    assert_eq!(w.equipment.stockpiles[b as usize][0], 3);
    assert_eq!(w.equipment.named_inventory.stock[b as usize].2.get(&key), Some(&3));
    assert_eq!(w.equipment.named_inventory.captured[a as usize].2.get(&key), Some(&4));
    assert_eq!(w.equipment.named_inventory.captured[c as usize].2.get(&key), Some(&3));
    assert!(full_world_batch_properties_valid(&w));
    hand_over_capitulation_spoils(&mut discarded, b, &[], &taken, a, 0.0, &Default::default(), [0; crate::sim::KINDS]);
    assert!(discarded.equipment.named_inventory.stock[b as usize].is_empty());
    assert!(full_world_batch_properties_valid(&discarded));
}
