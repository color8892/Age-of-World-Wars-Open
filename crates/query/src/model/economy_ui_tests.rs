use super::*;

#[test]
fn trade_offers_exclude_self_and_partial_lots_and_separate_resources() {
    let mut snap = Snapshot {
        trade_offers: vec![[8; aoww_world::res::N]; 4],
        trade_sea: vec![true, true, true, false],
        trades: vec![(1, 0, 2), (1, 0, 1), (1, 1, 9)],
        ..Default::default()
    };
    snap.res_units[0] = 8;
    snap.res_convoys[0] = 0.5;
    snap.trade_offers[2][0] = 7;
    let rows = trade_offers(&snap, 0, 0);
    assert_eq!(rows.iter().map(|r| (r.seller, r.bought, r.convoys)).collect::<Vec<_>>(), [(1, 24, 4.0), (3, 0, 0.0)]);
    assert!(trade_offers(&snap, 0, usize::MAX).is_empty());
}

#[test]
fn shortage_orders_by_ratio_then_deficit_then_province() {
    let mut snap = Snapshot {
        controller: vec![1, 0, 0, 0],
        supply_demand: vec![40, 10, 10, 10],
        supply: vec![0, 5, 2, 2],
        supply_ratio: vec![0, 500, 500, 500],
        ..Default::default()
    };
    assert_eq!(supply_shortage(&snap, 0), (3, Some(2)));
    snap.supply_ratio[1] = 490;
    assert_eq!(supply_shortage(&snap, 0), (3, Some(1)));
    assert_eq!(supply_shortage(&snap, 2), (0, None));
}
