pub mod carrier_battle {
    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn carrier_internal_reserved(w: &World, wing: u32) -> bool {
        aoww_sim_naval_air::carrier_battle::carrier_internal_reserved(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    #[cfg(any(test, feature = "test-support"))]
    use crate::naval_ship_combat::CombatShip;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{BTreeMap, Bin, CommandError, CountryId, World};
    pub use aoww_sim_naval_air::carrier_battle::{CarrierBattleDeck, carrier_battle_deck, carrier_offensive_ratio};

    pub fn carrier_offensive_stance_check(w: &World, owner: CountryId, ship: u64, stance: u8) -> Result<(), CommandError> {
        aoww_sim_naval_air::carrier_battle::carrier_offensive_stance_check(w, &CORE_NAVAL_AIR_HOST, owner, ship, stance)
            .map_err(CommandError::from)
    }

    pub(crate) fn set_carrier_offensive_stance(w: &mut World, owner: CountryId, ship: u64, stance: u8) -> Result<(), CommandError> {
        aoww_sim_naval_air::carrier_battle::set_carrier_offensive_stance(w, &CORE_NAVAL_AIR_HOST, owner, ship, stance)
            .map_err(CommandError::from)
    }

    pub(in crate::sim) fn state_carrier_battle_decks(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::carrier_battle::state_carrier_battle_decks(w, &CORE_NAVAL_AIR_HOST, b);
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn carrier_internal_daily_fuel_request(w: &World, wing: &crate::sim::AirWing) -> Option<f64> {
        aoww_sim_naval_air::carrier_battle::carrier_internal_daily_fuel_request(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub(in crate::sim) fn finish_physical_air_losses(w: &mut World, by_wing: BTreeMap<(u16, u32), Vec<(Option<u32>, u32)>>) -> bool {
        aoww_sim_naval_air::carrier_battle::finish_physical_air_losses(w, &CORE_NAVAL_AIR_HOST, by_wing)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::sim) fn tick_carrier_battle_air(
        w: &mut World,
        zone: u16,
        hour: u64,
        start: u64,
        sides: [&[CombatShip]; 2],
        detected_submarines: [&std::collections::BTreeSet<crate::naval_ship_runtime::ShipId>; 2],
    ) {
        aoww_sim_naval_air::carrier_battle::tick_carrier_battle_air(w, &CORE_NAVAL_AIR_HOST, zone, hour, start, sides, detected_submarines);
    }
}

pub(crate) mod naval_mines {
    pub use aoww_sim_naval_air::naval_mines::validate_naval_mine_runtime;
}

pub mod naval_support {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};
    use aoww_navy::naval_ship_catalog::ResolvedDesign;

    use aoww_navy::naval_ship_runtime::ShipInstance;
    pub use aoww_sim_naval_air::naval_support::{
        NavalSupportEffects, naval_ship_has_support_actor, naval_support_catalog_refusal, naval_support_crew, naval_support_crew_for_ship,
        naval_support_hourly_work, naval_support_ship_position, prune_naval_support_wear,
    };

    pub struct NavalSupportBatchCache<'a>(aoww_sim_naval_air::naval_support::NavalSupportBatchCache<'a>);

    impl<'a> NavalSupportBatchCache<'a> {
        pub(in crate::sim) fn new(world: &'a World) -> Self {
            Self(aoww_sim_naval_air::naval_support::NavalSupportBatchCache::new(world))
        }

        pub(in crate::sim) fn ship_id_effects_after(
            &mut self,
            world: &'a World,
            id: u64,
            after: Option<&std::collections::BTreeMap<u64, f32>>,
        ) -> NavalSupportEffects {
            self.0.ship_id_effects_after(world, &CORE_NAVAL_AIR_HOST, id, after)
        }
    }

    pub fn naval_ship_support_info(w: &World, id: u64) -> NavalSupportEffects {
        aoww_sim_naval_air::naval_support::naval_ship_support_info(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, id)
    }

    pub fn naval_ship_support_sources(w: &World, id: u64) -> Vec<u64> {
        aoww_sim_naval_air::naval_support::naval_ship_support_sources(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, id)
    }

    pub(in crate::sim) fn resolve_naval_support_fit(w: &World, ship: &ShipInstance) -> Result<ResolvedDesign, String> {
        aoww_sim_naval_air::naval_support::resolve_naval_support_fit(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, ship)
    }

    pub(in crate::sim) fn prepare_naval_support_wear_interval(w: &mut World, start: u64) {
        let host = &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
        aoww_sim_naval_air::naval_support::prepare_naval_support_wear_interval(w, host, start);
    }

    pub(in crate::sim) fn advance_naval_support_wear(w: &mut World, end: u64) {
        aoww_sim_naval_air::naval_support::advance_naval_support_wear(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, end);
    }

    pub(in crate::sim) fn state_naval_support(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_support::state_naval_support(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod naval_condition {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    use crate::sim::{Bin, World};
    #[cfg(feature = "test-support")]
    use aoww_navy::naval_ship_combat::CombatShip;
    pub use aoww_sim_naval_air::naval_condition::{
        clear_naval_condition_country, naval_base_organisation, naval_ship_in_chase, validate_naval_chase_targets,
    };

    pub fn naval_ship_organisation(w: &World, id: u64) -> Option<(f32, f32)> {
        aoww_sim_naval_air::naval_condition::naval_ship_organisation(w, &CORE_NAVAL_AIR_HOST, id)
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn naval_engagement_will(w: &World, sides: &[Vec<CombatShip>]) -> [(bool, bool); 2] {
        let zone =
            sides.first().into_iter().flatten().find_map(|s| crate::sim::naval_air_recon::naval_recon_ship_zone(w, s.id.0)).unwrap_or(0);
        let hour = w.event_queue.script_military_hour.or(w.naval.search_runtime.last_hour).unwrap_or(w.day as u64 * 24);
        crate::sim::naval_assessment::naval_engagement_will_at(w, sides, zone, hour)
    }

    pub(in crate::sim) fn state_naval_condition(world: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_condition::state_naval_condition(world, b);
    }
}

pub(crate) mod naval_assessment {
    use crate::naval_ship_combat::CombatShip;
    use crate::naval_ship_runtime::{ShipId, ShipStatus};
    use crate::sim::World;
    #[cfg(feature = "test-support")]
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::naval_search_runtime::{ContactQuality, SearchHourInput};
    use crate::sim::naval_ships::{NavalLiveStatsIndex, naval_country_modifiers_with_index};
    use crate::sim::repair_ship_fuel::NavalFuelRatioMemo;
    pub use aoww_sim_naval_air::naval_assessment::{
        clear_naval_strength_country, prune_naval_strength_observations, snapshot, state_naval_strength_observations,
        validate_naval_strength_observations,
    };
    use aoww_world::state::naval_assessment::NavalStrengthShip;

    #[cfg(feature = "test-support")]
    pub fn naval_strength_ship(w: &World, id: u64) -> Option<NavalStrengthShip> {
        aoww_sim_naval_air::naval_assessment::naval_strength_ship(w, &CORE_NAVAL_AIR_HOST, id)
    }

    pub(in crate::sim) fn naval_strength_ship_indexed<'a>(
        w: &'a World,
        index: &mut NavalLiveStatsIndex<'a>,
        fuel: &mut NavalFuelRatioMemo,
        id: u64,
    ) -> Option<NavalStrengthShip> {
        let instance = w.naval.runtime.ship(ShipId(id)).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0)?;
        let design = crate::sim::naval_construction::designs::shared_service_design(w, instance).ok()?;
        let mut combat = CombatShip::from_shared_design(instance, &w.st.naval_catalog, &design);
        if let Some(s) = w.naval.equipment_snapshots.get(&id) {
            combat.stats.apply_equipment_bonus(&s.combined_bonus());
        }
        naval_country_modifiers_with_index(w, index, instance, &mut combat, |id| fuel.ship(w, id));
        Some(snapshot(&combat))
    }

    pub(in crate::sim) fn capture_naval_strength_observations(
        w: &mut World,
        hour: u64,
        inputs: &[SearchHourInput],
        fuel: &mut NavalFuelRatioMemo,
        ships: Option<&std::collections::HashMap<u64, CombatShip>>,
    ) {
        let frozen: std::collections::BTreeMap<u64, Option<NavalStrengthShip>> = {
            let w: &World = w;
            let mut index = None;
            let mut frozen = std::collections::BTreeMap::new();
            for input in inputs {
                if !input.observations.iter().any(|q| q.is_some_and(|q| q != ContactQuality::None)) {
                    continue;
                }
                for &id in &input.identity.members {
                    frozen.entry(id).or_insert_with(|| {
                        // Weather adjusts speed, hit chance and detection.
                        // The strength snapshot reads none of those fields.
                        if let Some(ship) = ships.and_then(|s| s.get(&id)) {
                            return Some(snapshot(ship));
                        }
                        let index = index.get_or_insert_with(|| NavalLiveStatsIndex::new(w));
                        naval_strength_ship_indexed(w, index, fuel, id)
                    });
                }
            }
            frozen
        };
        aoww_sim_naval_air::naval_assessment::capture_naval_strength_observations(w, hour, inputs, frozen);
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn naval_engagement_will_at(w: &World, sides: &[Vec<CombatShip>], zone: u16, hour: u64) -> [(bool, bool); 2] {
        aoww_sim_naval_air::naval_assessment::naval_engagement_will_at(w, &CORE_NAVAL_AIR_HOST, sides, zone, hour)
    }
}

#[cfg(feature = "test-support")]
pub(crate) mod naval_search_stats_cache {
    use crate::naval_ship_combat::CombatShip;
    use crate::naval_ship_runtime::ShipInstance;
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::naval_ships::NavalLiveStatsIndex;
    use aoww_data::defines::NavalWeatherModifiers;
    pub use aoww_sim_naval_air::naval_search_stats_cache::NavalSearchStatsCache;
    pub use aoww_sim_naval_air::naval_search_stats_cache::RecipeProjectionCache;

    pub trait NavalSearchStatsCacheExt {
        fn ship(&mut self, w: &World, s: &ShipInstance, zone: u16, weather: Option<NavalWeatherModifiers>) -> Result<CombatShip, String>;
        fn ship_with_fuel(
            &mut self,
            w: &World,
            s: &ShipInstance,
            zone: u16,
            weather: Option<NavalWeatherModifiers>,
            fuel_ratio: impl FnMut(&World, u64) -> Option<u16>,
        ) -> Result<CombatShip, String>;
        fn ship_with_fuel_cached(
            &mut self,
            w: &World,
            s: &ShipInstance,
            zone: u16,
            weather: Option<NavalWeatherModifiers>,
            fuel_ratio: impl FnMut(&World, u64) -> Option<u16>,
            recipe_cache: &mut RecipeProjectionCache,
        ) -> Result<CombatShip, String>;
    }

    impl NavalSearchStatsCacheExt for NavalSearchStatsCache {
        fn ship(&mut self, w: &World, s: &ShipInstance, zone: u16, weather: Option<NavalWeatherModifiers>) -> Result<CombatShip, String> {
            self.ship_with_fuel(w, s, zone, weather, crate::sim::repair_ship_fuel::naval_ship_fuel_ratio)
        }

        fn ship_with_fuel(
            &mut self,
            w: &World,
            s: &ShipInstance,
            zone: u16,
            weather: Option<NavalWeatherModifiers>,
            fuel_ratio: impl FnMut(&World, u64) -> Option<u16>,
        ) -> Result<CombatShip, String> {
            let mut recipe_cache = RecipeProjectionCache::default();
            self.ship_with_fuel_cached(w, s, zone, weather, fuel_ratio, &mut recipe_cache)
        }

        fn ship_with_fuel_cached(
            &mut self,
            w: &World,
            s: &ShipInstance,
            zone: u16,
            weather: Option<NavalWeatherModifiers>,
            mut fuel_ratio: impl FnMut(&World, u64) -> Option<u16>,
            recipe_cache: &mut RecipeProjectionCache,
        ) -> Result<CombatShip, String> {
            let mut live_index = NavalLiveStatsIndex::new(w);
            aoww_sim_naval_air::naval_search_stats_cache::ship_with_fuel_indexed(
                self,
                w,
                &CORE_NAVAL_AIR_HOST,
                s,
                zone,
                weather,
                |w, ship, _| fuel_ratio(w, ship.id.0),
                recipe_cache,
                &mut live_index,
            )
        }
    }
}

pub(crate) mod naval_spotting {
    use crate::naval_ship_combat::CombatShip;
    use crate::sim::intel_visibility::NavalIntelMemo;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::naval_assessment::capture_naval_strength_observations;
    use crate::sim::naval_search_runtime::SearchHourInput;
    use crate::sim::repair_ship_fuel::NavalFuelRatioMemo;

    use crate::sim::{Bin, CountryId, World};
    #[cfg(feature = "test-support")]
    use aoww_navy::naval_search::SearchSources;

    pub use aoww_sim_naval_air::naval_spotting::{NavalSpottingHost, clear_naval_search_country};

    pub(in crate::sim) struct CoreSpottingHost {
        intel: std::cell::RefCell<NavalIntelMemo>,
        fuel: NavalFuelRatioMemo,
    }

    impl CoreSpottingHost {
        pub(in crate::sim) fn new() -> Self {
            Self { intel: std::cell::RefCell::new(NavalIntelMemo::default()), fuel: NavalFuelRatioMemo::new() }
        }
    }

    impl NavalSpottingHost for CoreSpottingHost {
        fn capture_naval_strength_observations(
            &mut self,
            w: &mut World,
            hour: u64,
            inputs: &[SearchHourInput],
            ships: Option<&std::collections::HashMap<u64, CombatShip>>,
        ) {
            capture_naval_strength_observations(w, hour, inputs, &mut self.fuel, ships);
        }

        fn independent_modifier_reads(&self) -> bool {
            crate::script::independent_modifier_reads()
        }

        fn prepare_naval_intel(&self, w: &World, pairs: &[(u16, u16)]) {
            self.intel.borrow_mut().prepare_search(w, pairs);
        }

        fn naval_intel_level(&self, w: &World, observer: CountryId, target: CountryId) -> (f64, bool) {
            self.intel.borrow_mut().navy_level(w, observer, target)
        }

        fn search_fuel(&mut self) -> &mut aoww_sim_naval_air::repair_ship_fuel::NavalFuelRatioMemo {
            &mut self.fuel.0
        }

        #[cfg(feature = "test-support")]
        fn night_oracle_enabled(&self) -> bool {
            crate::testkit::spotting::night_oracle_enabled()
        }

        #[cfg(feature = "test-support")]
        fn capture_enabled(&self) -> bool {
            crate::testkit::spotting::capture_enabled()
        }

        #[cfg(feature = "test-support")]
        fn capture_navy_source(&self, observer: u16, zone: u16, sub: bool, id: u64, before: f64, after: f64) {
            crate::testkit::spotting::capture_navy_source(observer, zone, sub, id, before, after);
        }

        #[cfg(feature = "test-support")]
        fn capture_source_parts(&self, observer: u16, target: aoww_navy::naval_search::SearchTarget, raw: &SearchSources) {
            crate::testkit::spotting::capture_source_parts(observer, target, raw);
        }
    }

    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn advance_naval_search(
        w: &mut World,
        hour: u64,
        rules: &aoww_navy::naval_search::SearchRules,
        inputs: &[SearchHourInput],
    ) -> Result<bool, &'static str> {
        let mut spotting_host = CoreSpottingHost::new();
        aoww_sim_naval_air::naval_spotting::advance_naval_search(w, &CORE_NAVAL_AIR_HOST, &mut spotting_host, hour, rules, inputs)
    }

    pub(in crate::sim) fn reconcile_naval_search(w: &mut World) {
        aoww_sim_naval_air::naval_spotting::reconcile_naval_search(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn reconcile_naval_search_fleet(w: &mut World, fleet_id: u32) {
        aoww_sim_naval_air::naval_spotting::reconcile_naval_search_fleet(w, &CORE_NAVAL_AIR_HOST, fleet_id);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::sim) fn naval_search_reconciled(w: &World) -> bool {
        aoww_sim_naval_air::naval_spotting::naval_search_reconciled(w, &CORE_NAVAL_AIR_HOST)
    }

    pub(in crate::sim) fn state_naval_search_runtime(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::naval_spotting::state_naval_search_runtime(w, &CORE_NAVAL_AIR_HOST, b);
    }

    pub(in crate::sim) fn validate_naval_search_references(w: &World) -> bool {
        aoww_sim_naval_air::naval_spotting::validate_naval_search_references(w, &CORE_NAVAL_AIR_HOST)
    }
}
