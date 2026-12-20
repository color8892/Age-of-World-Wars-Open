use super::*;

#[test]
fn trade_civs_sums_a_countrys_import_deals() {
    let mut t = TradeState::new(2);
    t.trades[1] = vec![
        Trade { seller: 0, res: 0, factories: 2, ..Default::default() },
        Trade { seller: 0, res: 4, factories: 3, ..Default::default() },
    ];
    assert_eq!((t.trade_civs(0), t.trade_civs(1), t.trade_civs(9)), (0, 5, 0));
}

#[test]
fn saved_books_round_trip_and_the_route_cache_is_not_saved() {
    let mut t = TradeState::new(2);
    t.trades[0].push(Trade { seller: 1, res: 6, factories: 1, manual: true, sea: true });
    t.trade_manual[1] = true;
    t.res_production[0][4] = 12;
    t.res_shortage[1][0] = 0.5;
    t.routes.insert(
        (0, 1),
        crate::trade::CachedLandRoute { checked_day: 3, capitals: [aoww_types::ProvinceId(0), aoww_types::ProvinceId(1)], connected: true },
    );
    let mut w = Bin::writer();
    t.state(&mut w, 2);
    let bytes = w.written().unwrap();
    let mut back = TradeState::new(2);
    let mut r = Bin::reader(bytes);
    back.state(&mut r, 2);
    r.done().unwrap();
    assert_eq!(back.trades, t.trades);
    assert_eq!(back.trade_manual, t.trade_manual);
    assert_eq!(back.res_production, t.res_production);
    assert_eq!(back.res_shortage, t.res_shortage);
    assert!(back.routes.is_empty());
}

#[test]
fn a_book_for_another_country_count_is_refused() {
    let mut w = Bin::writer();
    TradeState::new(3).state(&mut w, 3);
    let mut r = Bin::reader(w.written().unwrap());
    TradeState::new(2).state(&mut r, 2);
    assert!(r.done().is_err());
}

#[test]
fn deal_units_for_terms_applies_bonus_privilege_and_floor() {
    assert_eq!(deal_units_for_terms(8, 0.0, None), 8);
    assert_eq!(deal_units_for_terms(8, 2.0, None), 6);
    assert_eq!(deal_units_for_terms(8, 20.0, None), 1);

    // Negative privilege cost factor increases units per deal.
    assert_eq!(deal_units_for_terms(8, 0.0, Some(-0.5)), 16);
    assert_eq!(deal_units_for_terms(8, 2.0, Some(-0.5)), 14);
    // Positive privilege cost factor cannot reduce below base_units before bonus.
    assert_eq!(deal_units_for_terms(8, 0.0, Some(0.5)), 8);
    assert_eq!(deal_units_for_terms(8, 10.0, Some(-0.5)), 6);
    assert_eq!(deal_units_for_terms(8, 20.0, Some(-0.5)), 1);
}

#[test]
fn manual_contract_deal_fit_rounds_up_and_caps_at_max_factories() {
    assert_eq!(manual_contract_deal_fit(16, 8, 5), 2);
    assert_eq!(manual_contract_deal_fit(17, 8, 5), 3);
    assert_eq!(manual_contract_deal_fit(0, 8, 5), 0);
    assert_eq!(manual_contract_deal_fit(100, 8, 5), 5);
    assert_eq!(manual_contract_deal_fit(3, 0, 5), 3);
}

#[test]
fn compute_market_offers_splits_public_and_kept_back_shares() {
    let production = [[100, 40], [50, 0]];
    let min_export = [0.5, 1.0];
    let kept_back = [0.4, 0.5, 0.5];
    let (offers, extra) = compute_market_offers(&production, &min_export, &kept_back);
    assert_eq!(offers, vec![[50, 20], [50, 0]]);
    // Country 0: kept back 50 and 20 -> 0.4 * = 20 and 8. Country 1: all exported -> 0.
    assert_eq!(extra, vec![[20, 8], [0, 0]]);

    let (offers_zero, extra_zero) = compute_market_offers(&production, &[0.25, 0.25], &[0.0, -0.5]);
    assert_eq!(offers_zero, vec![[25, 10], [12, 0]]);
    assert_eq!(extra_zero, vec![[0, 0], [0, 0]]);
}
