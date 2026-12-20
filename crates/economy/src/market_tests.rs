use super::*;

/// A small world: country 0 buys; sellers are listed by id with their properties.
#[derive(Default)]
struct Fake {
    blocked: Vec<u16>,
    privileged: Vec<(u16, f64)>,
    sea: Vec<u16>,
    no_route: Vec<u16>,
    units: i32,
    convoys_per_unit: f32,
    route_checks: Vec<u16>,
}

impl MarketWorld for Fake {
    fn may_sell(&self, _buyer: CountryId, seller: CountryId) -> bool {
        !self.blocked.contains(&seller.raw())
    }
    fn deal_units(&self, _buyer: CountryId, _seller: CountryId, _resource: usize) -> i32 {
        self.units
    }
    fn kept_back_share(&self, seller: CountryId, _buyer: CountryId) -> f64 {
        self.privileged.iter().find(|(s, _)| *s == seller.raw()).map_or(0.0, |(_, share)| *share)
    }
    fn convoys_per_unit(&self, _resource: usize) -> f32 {
        self.convoys_per_unit
    }
    fn land_connected(&mut self, _buyer: CountryId, seller: CountryId) -> bool {
        self.route_checks.push(seller.raw());
        !self.sea.contains(&seller.raw())
    }
    fn sea_route_open(&mut self, _buyer: CountryId, seller: CountryId) -> bool {
        !self.no_route.contains(&seller.raw())
    }
}

fn buyer(deficits: &[i32; 2], free_civs: i64) -> Buyer<'_, 2> {
    Buyer { id: 0, deficits, free_civs, convoys_used: 0.0, free_convoys: 0.0 }
}

#[test]
fn first_seller_with_a_whole_deal_wins_until_the_deficit_is_covered() {
    let mut world = Fake { units: 8, ..Default::default() };
    let mut offers = vec![[0, 0], [4, 0], [16, 0], [32, 0]];
    let mut extra = vec![[0; 2]; 4];
    let deals = fill_deficits(&mut world, buyer(&[20, 0], 10), 4, &mut offers, &mut extra);
    let sellers: Vec<u16> = deals.iter().map(|d| d.seller).collect();
    assert_eq!(sellers, [2, 2, 3], "seller 1 cannot fill a deal; 2 runs dry after two; 24 units cover 20");
    assert_eq!(offers, [[0, 0], [4, 0], [0, 0], [24, 0]]);
}

#[test]
fn each_deal_costs_a_free_factory() {
    let mut world = Fake { units: 8, ..Default::default() };
    let mut offers = vec![[0, 0], [80, 0]];
    let mut extra = vec![[0; 2]; 2];
    assert_eq!(fill_deficits(&mut world, buyer(&[80, 0], 3), 2, &mut offers, &mut extra).len(), 3);
    assert!(fill_deficits(&mut world, buyer(&[80, 0], 0), 2, &mut offers, &mut extra).is_empty());
}

#[test]
fn blocked_sellers_and_the_buyer_itself_are_skipped() {
    let mut world = Fake { units: 8, blocked: vec![1], ..Default::default() };
    let mut offers = vec![[99, 0], [99, 0], [8, 0]];
    let mut extra = vec![[0; 2]; 3];
    let deals = fill_deficits(&mut world, buyer(&[16, 0], 9), 3, &mut offers, &mut extra);
    assert_eq!(deals, [Deal { seller: 2, resource: 0, units: 8, sea: false }]);
    assert_eq!(world.route_checks, [2], "routes are only checked for sellers that can fill a deal");
}

#[test]
fn a_privileged_buyer_spends_the_kept_back_share_first() {
    let mut world = Fake { units: 8, privileged: vec![(1, 1.0)], ..Default::default() };
    let mut offers = vec![[0, 0], [5, 0], [0, 0]];
    let mut extra = vec![[0, 0], [5, 0], [8, 0]];
    let deals = fill_deficits(&mut world, buyer(&[8, 0], 9), 3, &mut offers, &mut extra);
    assert_eq!(deals.len(), 1);
    assert_eq!((offers[1][0], extra[1][0]), (2, 0), "5 from the kept share, 3 from the open offer");
    assert_eq!(extra[2][0], 8, "an unprivileged seller's kept share stays closed");
}

#[test]
fn sea_deals_need_a_route_and_free_convoys() {
    let mut world = Fake { units: 8, convoys_per_unit: 0.5, sea: vec![1, 2], no_route: vec![1], ..Default::default() };
    let mut offers = vec![[0, 0], [99, 0], [99, 0]];
    let mut extra = vec![[0; 2]; 3];
    let b = Buyer { id: 0, deficits: &[24, 0], free_civs: 9, convoys_used: 1.0, free_convoys: 10.0 };
    let deals = fill_deficits(&mut world, b, 3, &mut offers, &mut extra);
    let sea_deal = Deal { seller: 2, resource: 0, units: 8, sea: true };
    assert_eq!(deals, [sea_deal, sea_deal], "seller 1 has no route; 4 convoys a deal: 1 + 4 + 4 fits 10, a third does not");
}

#[test]
fn resources_are_bought_in_index_order() {
    let mut world = Fake { units: 8, ..Default::default() };
    let mut offers = vec![[0, 0], [8, 8]];
    let mut extra = vec![[0; 2]; 2];
    let deals = fill_deficits(&mut world, buyer(&[0, 5], 9), 2, &mut offers, &mut extra);
    assert_eq!(deals, [Deal { seller: 1, resource: 1, units: 8, sea: false }], "a non-positive deficit buys nothing");
}

#[test]
fn a_buyer_with_part_of_the_terms_uses_that_part_of_the_kept_back_share() {
    let mut world = Fake { units: 8, privileged: vec![(1, 0.5)], ..Default::default() };
    let mut offers = vec![[0, 0], [4, 0]];
    let mut extra = vec![[0, 0], [10, 0]];
    let deals = fill_deficits(&mut world, buyer(&[8, 0], 9), 2, &mut offers, &mut extra);
    assert_eq!(deals.len(), 1, "half of the 10 kept back and the 4 offered fill a deal of 8");
    assert_eq!((offers[1][0], extra[1][0]), (1, 5));
    assert_eq!(usable_kept_back(7, 0.5), 3, "rounded down");
    assert_eq!(usable_kept_back(7, 1.0), 7);
    assert_eq!(usable_kept_back(7, 0.0), 0);
}

#[test]
fn priorities_are_recomputed_and_land_preserves_the_only_sea_lot() {
    let mut world = Fake { units: 8, sea: vec![1], convoys_per_unit: 1.0, ..Default::default() };
    let mut offers = [[0, 0], [16, 8], [16, 0]];
    let b = Buyer { free_convoys: 8.0, ..buyer(&[16, 8], 2) };
    // After one lot of resource zero, its marginal gain falls below resource one.
    let score = |remaining: &[i32; 2], r: usize, _units: i32| if r == 1 { (10, 0) } else { (remaining[0] as u64, 0) };
    let settle = clear_orders(&mut world, b, 3, &mut offers, &mut [[0; 2]; 3], OrderPolicy::Productive(&score));
    assert_eq!(settle.deals.iter().map(|d| (d.seller, d.resource)).collect::<Vec<_>>(), [(2, 0), (1, 1)]);
    assert_eq!(settle.stopped, [Some(BlockedBy::Factories), None]);
    assert_eq!(offers, [[0, 0], [16, 0], [8, 0]]);
}

#[test]
fn unfilled_orders_explain_actual_constraints_without_spending_stock() {
    let mut world = Fake { units: 8, blocked: vec![2], sea: vec![3, 4], no_route: vec![3], convoys_per_unit: 1.0, ..Default::default() };
    let mut offers = [[0; 4], [7, 0, 0, 0], [0, 8, 0, 0], [0, 0, 8, 0], [0, 0, 0, 8]];
    let before = offers;
    let b = Buyer { id: 0, deficits: &[5; 4], free_civs: 10, convoys_used: 0.0, free_convoys: 7.0 };
    let result = clear_orders(&mut world, b, 5, &mut offers, &mut [[0; 4]; 5], OrderPolicy::Productive(&|_, _, _| (1, 1)));
    assert!(result.deals.is_empty());
    assert_eq!(result.stopped, [BlockedBy::NoWholeLot, BlockedBy::Access, BlockedBy::SeaRoute, BlockedBy::Convoys].map(Some));
    assert_eq!(offers, before);
}

#[test]
fn stale_quotes_cannot_overbook_the_same_convoys() {
    let mut world = Fake { units: 8, sea: vec![1], convoys_per_unit: 1.0, ..Default::default() };
    let mut offers = [[0; 2], [8, 8]];
    let b = Buyer { free_convoys: 8.0, ..buyer(&[8, 8], 2) };
    let result = clear_orders(&mut world, b, 2, &mut offers, &mut [[0; 2]; 2], OrderPolicy::Productive(&|_, r, _| (r as u64, 0)));
    assert_eq!(result.deals, [Deal { seller: 1, resource: 1, units: 8, sea: true }]);
    assert_eq!(result.stopped, [Some(BlockedBy::Convoys), None]);
    assert_eq!(offers[1], [8, 0]);
}
