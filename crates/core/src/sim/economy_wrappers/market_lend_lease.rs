pub mod market {
    #[allow(unused_imports)]
    use crate::sim::Bin;
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::market::{
        EMBARGO_TENSION, EquipmentSubsidy, MARKET_CAPTURED_PRICE_FACTOR, MarketError, MarketOffer, PurchaseContract, add_equipment_subsidy,
        embargo_cost_hundredths, give_market_access, is_embargoed_by, market_civs_paid, market_kind, market_kinds, market_model_kind,
        market_open, market_unit_price, next_purchase_id, note_market_cargo_lost, purchase_landed, set_embargo,
    };
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn can_change_embargo(w: &World, from: u16, to: u16, on: bool) -> Result<(), crate::sim::CommandError> {
        aoww_sim_economy::market::can_change_embargo(w, from, to, on).map_err(crate::sim::CommandError::from)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn has_market_access_with(w: &World, a: u16, b: u16) -> bool {
        aoww_sim_economy::market::has_market_access_with(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, a, b)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn check_purchase(w: &World, buyer: CountryId, seller: CountryId, kind: u8, amount: u32, factories: u8) -> Result<(), MarketError> {
        aoww_sim_economy::market::check_purchase(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, buyer, seller, kind, amount, factories)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_market_offer(w: &mut World, seller: CountryId, kind: u8, amount: u32, price: u8) -> bool {
        aoww_sim_economy::market::set_market_offer(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, seller, kind, amount, price)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn seller_accepts(w: &World, seller: CountryId, buyer: CountryId) -> bool {
        aoww_sim_economy::market::seller_accepts(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, seller, buyer)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn buy_from_market(
        w: &mut World,
        buyer: CountryId,
        seller: CountryId,
        kind: u8,
        amount: u32,
        factories: u8,
    ) -> Result<u32, MarketError> {
        aoww_sim_economy::market::buy_from_market(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, buyer, seller, kind, amount, factories)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn cancel_purchase(w: &mut World, id: u32) -> bool {
        aoww_sim_economy::market::cancel_purchase(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, id)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn subsidy_applies(w: &World, s: &EquipmentSubsidy, kind: u8, seller: CountryId) -> bool {
        aoww_sim_economy::market::subsidy_applies(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, s, kind, seller)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn tick_market(w: &mut World) {
        aoww_sim_economy::market::tick_market(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn state_market(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::market::state_market(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, b)
    }
}

pub(crate) mod market_ai {
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn tick_market_ai(world: &mut World) {
        aoww_sim_economy::market_ai::tick_market_ai(world, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
}

pub mod market_models {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use aoww_sim_economy::lend_lease::LendLeaseShipment;
    #[allow(unused_imports)]
    use aoww_sim_economy::market::MarketError;
    #[allow(unused_imports)]
    use aoww_sim_economy::market::PurchaseContract;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::market_models::{
        exact_market_generic_offer_fits, exact_market_generic_purchase_fits, has_exact_market_commitments, market_committed,
        market_generic_land_cargo, market_pool_total,
    };
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn market_pool_stock(w: &World, seller: CountryId, kind: u8, model: u32, captured: bool) -> Result<i64, MarketError> {
        aoww_sim_economy::market_models::market_pool_stock(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, seller, kind, model, captured)
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn market_model_unit_price(w: &World, kind: u8, model: u32, price: u8) -> Result<u32, MarketError> {
        aoww_sim_economy::market_models::market_model_unit_price(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, kind, model, price)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn market_pool_unit_price(w: &World, kind: u8, model: u32, price: u8, captured: bool) -> Result<u32, MarketError> {
        aoww_sim_economy::market_models::market_pool_unit_price(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            kind,
            model,
            price,
            captured,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn check_market_pool_offer(
        w: &World,
        seller: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        price: u8,
        captured: bool,
    ) -> Result<(), MarketError> {
        aoww_sim_economy::market_models::check_market_pool_offer(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            seller,
            kind,
            model,
            amount,
            price,
            captured,
        )
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_market_model_offer(
        w: &mut World,
        seller: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        price: u8,
    ) -> Result<(), MarketError> {
        aoww_sim_economy::market_models::set_market_model_offer(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            seller,
            kind,
            model,
            amount,
            price,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn check_pool_purchase(
        w: &World,
        buyer: CountryId,
        seller: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        factories: u8,
        captured: bool,
    ) -> Result<(), MarketError> {
        aoww_sim_economy::market_models::check_pool_purchase(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            buyer,
            seller,
            kind,
            model,
            amount,
            factories,
            captured,
        )
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn market_model_stock(w: &World, seller: CountryId, kind: u8, model: u32) -> Result<i64, MarketError> {
        aoww_sim_economy::market_models::market_model_stock(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, seller, kind, model)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn set_market_pool_offer(
        w: &mut World,
        seller: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        price: u8,
        captured: bool,
    ) -> Result<(), MarketError> {
        aoww_sim_economy::market_models::set_market_pool_offer(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            seller,
            kind,
            model,
            amount,
            price,
            captured,
        )
    }
    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn buy_model_from_market(
        w: &mut World,
        buyer: CountryId,
        seller: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        factories: u8,
    ) -> Result<u32, MarketError> {
        aoww_sim_economy::market_models::buy_model_from_market(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            buyer,
            seller,
            kind,
            model,
            amount,
            factories,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn buy_pool_from_market(
        w: &mut World,
        buyer: CountryId,
        seller: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        factories: u8,
        captured: bool,
    ) -> Result<u32, MarketError> {
        aoww_sim_economy::market_models::buy_pool_from_market(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            buyer,
            seller,
            kind,
            model,
            amount,
            factories,
            captured,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn exact_market_shipment_valid(world: &World, s: &LendLeaseShipment) -> bool {
        aoww_sim_economy::market_models::exact_market_shipment_valid(world, &crate::sim::economy_host::CORE_ECONOMY_HOST, s)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn exact_market_state_valid(world: &World) -> bool {
        aoww_sim_economy::market_models::exact_market_state_valid(world, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
    pub mod aircraft {
        #[allow(unused_imports)]
        use crate::sim::EquipmentType;
        #[allow(unused_imports)]
        use crate::sim::World;
        #[allow(unused_imports)]
        use aoww_sim_economy::lend_lease::LendLeaseShipment;
        #[allow(unused_imports)]
        pub use aoww_sim_economy::market_models::aircraft::{
            market_air_model_reserve_stock, market_generic_aircraft_cargo, market_model_transport_points, market_stock_total,
        };
    }
}

pub mod lend_lease {
    #[allow(unused_imports)]
    use crate::sim::Bin;
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::lend_lease::{
        Cargo, LEND_LEASE_FUEL, LendLease, LendLeaseError, LendLeaseLine, LendLeaseShipment, PLANES, can_lend_lease, cancel_lend_lease,
        game_rule, is_lend_leasing, lend_lease, lend_lease_convoy_points, lend_lease_convoys_at_sea, lend_lease_convoys_in_zone,
        lend_lease_kind, lend_lease_tracks_production, note_lend_lease_model_production, note_lend_lease_production, plane_index,
        set_game_rule, sink_lend_lease_convoys,
    };
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn check_lend_lease_offer(
        w: &World,
        sender: CountryId,
        receiver: CountryId,
        lines: &[LendLeaseLine],
    ) -> Result<(), LendLeaseError> {
        aoww_sim_economy::lend_lease::check_lend_lease_offer(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, sender, receiver, lines)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn start_lend_lease(w: &mut World, sender: CountryId, receiver: CountryId, lines: &[LendLeaseLine]) -> Result<(), LendLeaseError> {
        aoww_sim_economy::lend_lease::start_lend_lease(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, sender, receiver, lines)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn add_missile_lend_lease_line(
        w: &mut World,
        sender: CountryId,
        receiver: CountryId,
        model: u32,
        amount: u32,
        monthly: bool,
        percent: bool,
        daily: bool,
    ) -> Result<(), LendLeaseError> {
        aoww_sim_economy::lend_lease::add_missile_lend_lease_line(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            sender,
            receiver,
            model,
            amount,
            monthly,
            percent,
            daily,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn tick_lend_lease(w: &mut World) {
        aoww_sim_economy::lend_lease::tick_lend_lease(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn lend_lease_state_valid(w: &World) -> bool {
        aoww_sim_economy::lend_lease::lend_lease_state_valid(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn convoys_for_lend_lease(w: &World, owner: CountryId) -> f64 {
        aoww_sim_economy::lend_lease::convoys_for_lend_lease(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, owner)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn ship_cargo(w: &mut World, s: u16, r: u16, cargo: Cargo, sea: Option<(aoww_logistics::shipments::SeaRoute, u32)>, contract: u32) {
        aoww_sim_economy::lend_lease::ship_cargo(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, s, r, cargo, sea, contract)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn ship_cargo_with_period(
        w: &mut World,
        s: u16,
        r: u16,
        cargo: Cargo,
        sea: Option<(aoww_logistics::shipments::SeaRoute, u32)>,
        contract: u32,
        autonomy_days: u32,
    ) {
        aoww_sim_economy::lend_lease::ship_cargo_with_period(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            s,
            r,
            cargo,
            sea,
            contract,
            autonomy_days,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn state_lend_leases(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::lend_lease::state_lend_leases(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, b)
    }
}

pub mod lend_lease_ai {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::KINDS;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use aoww_sim_economy::lend_lease::LendLeaseLine;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn lend_lease_surplus(world: &World, country: CountryId) -> [i64; KINDS] {
        aoww_sim_economy::lend_lease_ai::lend_lease_surplus(world, country)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn lend_lease_balance(world: &World, country: CountryId) -> [i64; KINDS] {
        aoww_sim_economy::lend_lease_ai::lend_lease_balance(world, country)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn lend_lease_offer(w: &World, sender: CountryId, receiver: CountryId, ai: bool, asked: bool) -> Vec<LendLeaseLine> {
        aoww_sim_economy::lend_lease_ai::lend_lease_offer(w, sender, receiver, ai, asked)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn lend_lease_desire(w: &World, sender: CountryId, receiver: CountryId) -> i32 {
        aoww_sim_economy::lend_lease_ai::lend_lease_desire(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, sender, receiver)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn ai_accepts_lend_lease_request(w: &World, asker: u16, supplier: u16) -> bool {
        aoww_sim_economy::lend_lease_ai::ai_accepts_lend_lease_request(w, &crate::sim::economy_host::CORE_ECONOMY_HOST, asker, supplier)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn tick_lend_lease_ai(w: &mut World) {
        aoww_sim_economy::lend_lease_ai::tick_lend_lease_ai(w, &crate::sim::economy_host::CORE_ECONOMY_HOST)
    }
}

pub(crate) mod lend_lease_aircraft {
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use crate::sim::equipment_inventory;
    #[allow(unused_imports)]
    use aoww_logistics::lots::EquipmentLots;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::lend_lease_aircraft::cargo_aircraft_batch_properties_valid;
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn draw_cargo_aircraft(
        w: &mut World,
        owner: CountryId,
        p: usize,
        want: i64,
        selected: &equipment_inventory::EquipmentLots,
    ) -> (i64, equipment_inventory::EquipmentLots) {
        aoww_sim_economy::lend_lease_aircraft::draw_cargo_aircraft(w, owner, p, want, selected)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn receive_cargo_aircraft(
        w: &mut World,
        owner: CountryId,
        counts: &[i64; 5],
        models: &equipment_inventory::EquipmentLots,
    ) -> ([i64; 5], equipment_inventory::EquipmentLots) {
        aoww_sim_economy::lend_lease_aircraft::receive_cargo_aircraft(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            owner,
            counts,
            models,
        )
    }
}

pub(crate) mod lend_lease_experience {
    #[allow(unused_imports)]
    pub use aoww_sim_economy::lend_lease_experience::{
        LendLeaseOrigin, LendLeasePool, NamedLendLeaseXpCarry, award_lend_lease_land_combat, award_lend_lease_use,
        award_named_lend_lease_land_combat, award_named_lend_lease_use, named_lend_lease_xp_valid, note_lend_lease_origins,
        reconcile_lend_lease_origins, state_lend_lease_origins, state_named_lend_lease_xp,
    };
}

pub mod lend_lease_missiles {
    #[allow(unused_imports)]
    use crate::sim::Bin;
    #[allow(unused_imports)]
    use crate::sim::CountryId;
    #[allow(unused_imports)]
    use crate::sim::World;
    #[allow(unused_imports)]
    use aoww_logistics::lots::EquipmentLots;
    #[allow(unused_imports)]
    use aoww_sim_economy::lend_lease::LendLeaseShipment;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::lend_lease_missiles::{
        MissileOriginLot, MissileOriginPool, add_missile_stock_origins, draw_launcher_origins, lot_total, lots_valid, merge_lots,
        missile_cargo_kinds, missile_lend_lease_convoy_points, remove_ancestor, surviving_missile_origins,
    };
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn missile_lend_lease_model_allowed(w: &World, sender: CountryId, receiver: CountryId, model: u32) -> bool {
        aoww_sim_economy::lend_lease_missiles::missile_lend_lease_model_allowed(
            w,
            &crate::sim::economy_host::CORE_ECONOMY_HOST,
            sender,
            receiver,
            model,
        )
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn draw_missile_stock(w: &mut World, owner: CountryId, model: u32, wanted: u32) -> (u32, Vec<MissileOriginLot>) {
        aoww_sim_economy::lend_lease_missiles::draw_missile_stock(w, owner, model, wanted)
    }
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn state_missile_lend_lease_origins(w: &mut World, b: &mut Bin) {
        aoww_sim_economy::lend_lease_missiles::state_missile_lend_lease_origins(w, b)
    }
}
