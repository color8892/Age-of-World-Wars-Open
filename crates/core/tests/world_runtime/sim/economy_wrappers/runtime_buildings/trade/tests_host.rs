// Keep this exact test path available to the fast economy suite.
mod market_regression_tests {
    use crate::sim::res;
    use crate::testkit::market::market;
    use aoww_core::testkit::scenarios::trade;

    #[test]
    fn manual_contract_reserves_supply_before_ai_buyers() {
        let mut w = market();
        crate::sim::trade::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
        assert_eq!(w.commerce.trade.trades[0].len(), 1);
        trade(&mut w);
        assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 8);
        assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 0);
        assert_eq!(w.commerce.trade.res_exported[2][res::TUNGSTEN], 8);
    }
}
