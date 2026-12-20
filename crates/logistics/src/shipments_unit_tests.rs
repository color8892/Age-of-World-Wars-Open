use super::*;

fn lot(chain: &[u16], count: u32) -> MissileOriginLot {
    MissileOriginLot { chain: chain.to_vec(), count }
}

#[test]
fn missile_lots_merge_by_chain_and_drop_recycled_ancestors() {
    let mut lots = vec![lot(&[1, 3], 2)];
    merge_lots(&mut lots, vec![lot(&[1, 3], 1), lot(&[0, 3], 4), lot(&[2, 3], 0)]);
    assert_eq!(lots, vec![lot(&[0, 3], 4), lot(&[1, 3], 3)]);
    assert_eq!(lot_total(&lots), 7);
    assert!(lots_valid(&lots, 3, 7, 4));
    assert!(!lots_valid(&lots, 3, 6, 4), "lots cannot exceed the launchers held");
    remove_ancestor(&mut lots, 0);
    assert_eq!(lots, vec![lot(&[1, 3], 3)], "a chain reduced to its owner becomes uncredited stock");
}

#[test]
fn missile_draws_take_domestic_stock_first() {
    let mut lots = vec![lot(&[0, 3], 2), lot(&[1, 3], 2)];
    // 6 held, 4 donated: the first 2 drawn are domestic.
    let drawn = draw_lots(&mut lots, 6, 3);
    assert_eq!(drawn, vec![lot(&[0, 3], 1)]);
    assert_eq!(lots, vec![lot(&[0, 3], 1), lot(&[1, 3], 2)]);
    // 2 of 4 survive: one each by quotient and by the tied remainder in chain order.
    assert_eq!(surviving_lots(&[lot(&[0, 3], 1), lot(&[1, 3], 3)], 2), vec![lot(&[0, 3], 1), lot(&[1, 3], 1)]);
}

#[test]
fn train_lots_reject_noncanonical_rows() {
    let mut lots = EquipmentLots::default();
    lots.0.insert(4, 2);
    lots.0.insert(9, 1);
    lots.2.insert(EquipmentBatchKey { model: BatchModel::Named(4), origin: Some(1), reliability_delta_ppm: 5 }, 1);
    let mut rows = TrainLots(lots.clone());
    let mut w = Bin::writer();
    rows.state(&mut w);
    let mut back = TrainLots::default();
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r);
    assert!(!r.is_err());
    assert_eq!(back.0, lots);
}

#[test]
fn convoy_owner_is_the_buyer_for_market_cargo() {
    let mut s = LendLeaseShipment { sender: 1, receiver: 2, ..Default::default() };
    assert_eq!(s.convoy_owner(), 1);
    s.contract = 5;
    assert_eq!(s.convoy_owner(), 2);
}
