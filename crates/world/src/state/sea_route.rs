use aoww_logistics::shipments::SeaRoute;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeRouteCache {
    pub from: Vec<u32>,
    pub to: Vec<u32>,
    pub route: Option<SeaRoute>,
    /// Closed passages encountered before settling the winning destination.
    /// Reopening one can improve the route even if the old path is still open.
    pub blocked: Vec<(u32, u32)>,
}
