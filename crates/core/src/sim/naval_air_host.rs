use crate::sim::{CountryId, WarContribution, World};
use aoww_sim_naval_air::{AirNavalContributionKind, NavalAirHost};

#[path = "naval_air_host/design.rs"]
mod design;
#[path = "naval_air_host/logistics.rs"]
mod logistics;

pub(crate) struct CoreNavalAirHost;

pub(crate) static CORE_NAVAL_AIR_HOST: CoreNavalAirHost = CoreNavalAirHost;

impl NavalAirHost for CoreNavalAirHost {
    fn credit_war_score(&self, w: &mut World, actor: u16, enemy: u16, kind: AirNavalContributionKind, amount: f64) {
        let mapped = match kind {
            AirNavalContributionKind::AirIcLoss => crate::sim::peace::WarContributionKind::AirIcLoss,
            AirNavalContributionKind::StrategicBombing => crate::sim::peace::WarContributionKind::StrategicBombing,
            AirNavalContributionKind::SunkShipManpower => crate::sim::peace::WarContributionKind::SunkShipManpower,
            AirNavalContributionKind::SunkShipIc => crate::sim::peace::WarContributionKind::SunkShipIc,
            AirNavalContributionKind::SunkConvoy => crate::sim::peace::WarContributionKind::SunkConvoy,
        };
        let score = crate::sim::peace::record_war_contribution(w, actor, enemy, mapped, amount);
        if score > 0.0 && crate::sim::exile::exile_host(w, actor).is_some() {
            crate::sim::exile::exile_war_score_legitimacy(w, actor, score);
        }
    }

    fn record_bombing_war_score(&self, w: &mut World, actor: u16, enemy: u16, hp: f64) {
        let score =
            crate::sim::peace::record_war_contribution(w, actor, enemy, crate::sim::peace::WarContributionKind::StrategicBombing, hp);
        if score <= 0.0 {
            return;
        }
        if crate::sim::exile::exile_host(w, actor).is_some() {
            crate::sim::exile::exile_war_score_legitimacy(w, actor, score);
        }
        match w.countries.bombing_war_score.iter_mut().find(|r| r.actor == actor && r.enemy == enemy) {
            Some(r) => r.score += score,
            None => w.countries.bombing_war_score.push(WarContribution { actor, enemy, score }),
        }
    }

    fn economy(&self, w: &World) -> Vec<(i64, i64, i64)> {
        crate::sim::trade::economy(w)
    }

    fn faction_theaters_valid(&self, w: &World) -> bool {
        crate::sim::faction_theaters::faction_theaters_valid(w)
    }

    fn fire_on_action(&self, w: &mut World, name: &str, root: CountryId, from: u16) {
        crate::sim::world_decisions::fire_on_action(w, name, root.raw(), from);
    }

    fn add_tension(&self, w: &mut World, delta: i32, cause: aoww_diplomacy::tension::TensionCause, a: CountryId, b: u16) {
        crate::sim::air_navy::add_tension(w, delta, cause, a.raw(), b);
    }

    fn script_trigger(&self, w: &World, script: &aoww_script::Script, country: CountryId) -> Option<bool> {
        crate::script::conditions::trigger(w, script, country.raw())
    }

    fn advisor_and_balance_modifiers(&self, w: &World, country: CountryId) -> (Vec<(String, f32)>, Vec<(String, f64)>) {
        let c = country.index();
        (crate::sim::character_traits::advisor_trait_modifiers(w, c), crate::sim::power_balance::power_balance_country_modifiers(w, c))
    }

    fn special_project_script_key_sums(&self, w: &World, country: CountryId, keys: &[String]) -> Vec<f64> {
        crate::sim::naval_air_host_helpers::special_project_script_key_sums(w, country, keys)
    }

    fn master_build_allowed(&self, w: &World, country: CountryId, state: u32) -> bool {
        crate::country_ai::master_build_allowed(w, country.raw(), state)
    }

    fn catalog_building_limit(&self, w: &World, state: usize, province: u32, building: &str, base_cap: i32) -> i32 {
        crate::sim::catalog_buildings::catalog_building_limit(w, state, province, building, base_cap)
    }

    fn state_building_slot_free(&self, w: &World, state: usize) -> i32 {
        crate::country_ai::state_building_slots(w, state) - crate::country_ai::state_used_slots(w, state)
    }

    fn railway_edge_level(&self, w: &World, a: u32, b: u32) -> u8 {
        crate::sim::supply::railway::railway_edge_level(w, a, b)
    }

    fn damage_railway_edge(&self, w: &mut World, a: u32, b: u32) -> bool {
        crate::sim::supply::railway::damage_railway_edge(w, a, b)
    }

    fn raid_launcher_busy(&self, w: &World, launcher: u32) -> bool {
        crate::sim::raids::setup::raid_unit_busy(
            w,
            crate::sim::raids::RaidUnit { kind: crate::sim::raids::RaidUnit::MISSILE_LAUNCHER, id: launcher },
        )
    }

    fn is_ally(&self, w: &World, a: CountryId, b: CountryId) -> bool {
        crate::sim::world_autonomy::is_ally(w, a.raw(), b.raw())
    }

    fn equipment_design_missile_info(
        &self,
        w: &World,
        owner: CountryId,
        model: u32,
    ) -> Option<(crate::sim::EquipmentType, String, bool, bool, bool)> {
        let d = crate::sim::equipment_inventory::equipment_design_any(w, model)?;
        let kind = d.kind?;
        let has_stats = ["air_range", "maximum_speed"].iter().all(|key| d.plan.stats.get(*key).is_some_and(|v| v.is_finite() && *v > 0.0));
        let tech_ready = crate::sim::equipment_designs::equipment_design(w, owner, model)
            .is_some_and(|owned| crate::sim::equipment_designs::design_technology_ready(w, owner, owned));
        Some((kind, d.plan.equipment.clone(), d.plan.complete, tech_ready, has_stats))
    }

    fn draw_missile_stock(
        &self,
        w: &mut World,
        owner: CountryId,
        design: u32,
        amount: u32,
    ) -> (u32, Vec<aoww_logistics::shipments::MissileOriginLot>) {
        crate::sim::lend_lease_missiles::draw_missile_stock(w, owner, design, amount)
    }

    fn add_missile_stock_origins(
        &self,
        w: &mut World,
        owner: CountryId,
        design: u32,
        origins: Vec<aoww_logistics::shipments::MissileOriginLot>,
    ) {
        crate::sim::lend_lease_missiles::add_missile_stock_origins(w, owner, design, origins);
    }

    fn merge_missile_origins(
        &self,
        dst: &mut Vec<aoww_logistics::shipments::MissileOriginLot>,
        src: Vec<aoww_logistics::shipments::MissileOriginLot>,
    ) {
        crate::sim::lend_lease_missiles::merge_lots(dst, src);
    }

    fn draw_launcher_origins(
        &self,
        launcher: &mut aoww_world::state::missiles::MissileLauncher,
        amount: u32,
    ) -> Vec<aoww_logistics::shipments::MissileOriginLot> {
        crate::sim::lend_lease_missiles::draw_launcher_origins(launcher, amount)
    }

    fn missile_lots_valid(
        &self,
        lots: &[aoww_logistics::shipments::MissileOriginLot],
        owner: CountryId,
        count: u64,
        n_countries: usize,
    ) -> bool {
        crate::sim::lend_lease_missiles::lots_valid(lots, owner.raw(), count, n_countries)
    }

    fn remove_missile_origin_ancestor(&self, lots: &mut Vec<aoww_logistics::shipments::MissileOriginLot>, country: CountryId) {
        crate::sim::lend_lease_missiles::remove_ancestor(lots, country.raw());
    }

    fn cancel_raid(&self, w: &mut World, owner: CountryId, id: u32) {
        let _ = crate::sim::raids::execution::cancel_raid(w, owner.raw(), id);
    }

    fn diag(&self, msg: &str) {
        crate::emit_diagnostic(format_args!("{msg}"));
    }

    fn design_type_unlocked(&self, w: &World, owner: CountryId, equipment: &str) -> bool {
        crate::sim::equipment_designs::design_type_unlocked(w, owner, equipment)
    }

    fn bounded_production_factories(&self, w: &World, owner: CountryId, factories: u32) -> u32 {
        crate::sim::cmd_economy::bounded_production_factories(w, owner, None, factories)
    }

    fn grant_and_start_missile_production(
        &self,
        w: &mut World,
        owner: CountryId,
        equipment: &str,
        factories: u32,
    ) -> Result<(u32, u32), String> {
        let mut staged = w.clone();
        let mut design = crate::sim::equipment_designs::EquipmentDesign { name: equipment.to_owned(), ..Default::default() };
        design.plan.equipment = equipment.to_owned();
        let id =
            crate::sim::equipment_designs::grant_equipment_design(&mut staged, owner, design, &Default::default(), &Default::default(), 0)
                .map_err(|e| e.to_string())?;
        let line = crate::sim::equipment_designs::add_design_production(&mut staged, owner, id, factories, 0.0, None, true)
            .map_err(|e| e.to_string())?;
        *w = staged;
        Ok((id, line))
    }

    fn apply_nuclear_land_damage(
        &self,
        world: &mut World,
        strike: &aoww_world::state::nuclear_strikes::NuclearStrike,
        provinces: &[u32],
        hour: u64,
    ) -> (i64, Vec<u32>) {
        crate::sim::naval_air_host_helpers::apply_nuclear_land_damage(world, strike, provinces, hour)
    }

    fn raid_damage_wing(&self, w: &mut World, actor: CountryId, wing: u32, count: u32) {
        crate::sim::raids::execution::raid_damage_wing(w, actor.raw(), wing, count);
    }

    fn fire_state_on_action(&self, w: &mut World, name: &str, actor: CountryId, state: usize) {
        crate::sim::world_decisions::fire_state_on_action(w, name, actor.raw(), state);
    }

    fn refresh_infra(&self, w: &mut World) {
        crate::sim::world_map_state::refresh_infra(w);
    }

    fn refresh_infra_at(&self, w: &mut World, province: usize) {
        crate::sim::world_map_state::refresh_infra_at(w, province);
    }

    fn refresh_nuclear_supply(&self, w: &mut World) {
        crate::sim::supply::refresh_nuclear_supply(w);
    }

    fn refresh_nuclear_supply_at(&self, w: &mut World, hour: u64) {
        crate::sim::supply::refresh_nuclear_supply_at(w, hour);
    }

    fn damage_state_building(&self, w: &mut World, state: usize, kind: u8, amount: u32) {
        crate::sim::occupation::damage_state_building(w, state, kind.into(), amount);
    }

    fn raid_building_level(&self, w: &World, province: u32, id: &str) -> u32 {
        crate::sim::raids::setup::raid_building_level(w, province, id)
    }

    fn province_modifier_values(&self, w: &World, key: &str) -> Vec<(u32, f32)> {
        crate::sim::leaders::province_modifier_values(w, key)
    }

    fn division_supply_need(&self, w: &World, division: &aoww_world::types::Division, consumption: &[(u32, f32)], hour: u64) -> i32 {
        crate::sim::army_hq::division_supply_need(w, division, consumption, hour)
    }

    fn player_fleet_available(&self, w: &World, owner: CountryId, id: u32) -> Result<(), aoww_sim_naval_air::naval_hold::NavalHoldError> {
        crate::sim::player_operations::player_fleet_available(w, owner, id).map_err(|e| match e {
            crate::sim::CommandError::Invalid(m) => aoww_sim_naval_air::naval_hold::NavalHoldError::Invalid(m),
            crate::sim::CommandError::Forbidden(m) => aoww_sim_naval_air::naval_hold::NavalHoldError::Forbidden(m),
            crate::sim::CommandError::Conflict(m) => aoww_sim_naval_air::naval_hold::NavalHoldError::Conflict(m),
            crate::sim::CommandError::NotFound(m) => aoww_sim_naval_air::naval_hold::NavalHoldError::NotFound(m),
            crate::sim::CommandError::Insufficient(m) => aoww_sim_naval_air::naval_hold::NavalHoldError::Insufficient(m),
            other => aoww_sim_naval_air::naval_hold::NavalHoldError::Other(other.to_string()),
        })
    }

    fn raid_ship_busy(&self, w: &World, ship: u64) -> bool {
        crate::sim::raid_origins::raid_ship_busy(w, ship)
    }

    fn same_faction(&self, w: &World, a: u16, b: u16) -> bool {
        crate::sim::world_autonomy::same_faction(w, a, b)
    }

    fn independent_modifier_reads(&self) -> bool {
        crate::script::independent_modifier_reads()
    }

    fn cache_mode_bypassed(&self) -> bool {
        crate::cache_mode::bypassed()
    }

    fn raid_wing_busy(&self, w: &World, wing: u32) -> bool {
        crate::sim::raids::setup::raid_unit_busy(w, crate::sim::raids::RaidUnit { kind: crate::sim::raids::RaidUnit::WING, id: wing })
    }

    fn exile_air_valid(&self, w: &World) -> bool {
        crate::sim::exile_air::exile_air_valid(w)
    }

    fn hot_profile_named(&self, name: &'static str) -> Option<Box<dyn std::any::Any>> {
        crate::sim::hot_profile::runtime_enabled().then(|| Box::new(crate::sim::hot_profile::named(name)) as Box<dyn std::any::Any>)
    }

    fn accrue_branch_experience(&self, w: &mut World, owner: CountryId, air: bool, gain: f64) {
        crate::sim::branch_experience::accrue_branch_experience(w, owner, air, gain);
    }

    fn equipment_design_any<'a>(&self, w: &'a World, id: u32) -> Option<&'a crate::sim::equipment_designs::EquipmentDesign> {
        crate::sim::equipment_inventory::equipment_design_any(w, id)
    }

    fn equipment_design_creation_state_valid(
        &self,
        w: &World,
        owner: CountryId,
        d: &crate::sim::equipment_designs::EquipmentDesign,
    ) -> bool {
        crate::sim::equipment_designs::design_creation_state_valid(w, owner, d)
    }

    fn equipment_design_reward_bonus(
        &self,
        w: &World,
        owner: CountryId,
        d: &crate::sim::equipment_designs::EquipmentDesign,
        key: &str,
    ) -> f64 {
        crate::sim::equipment_bonuses::effective_equipment_rewards(w, owner, d).bonus(key)
    }

    fn equipment_model_stat(
        &self,
        w: &World,
        owner: CountryId,
        d: &crate::sim::equipment_designs::EquipmentDesign,
        key: &str,
    ) -> Option<f64> {
        crate::sim::equipment_bonuses::equipment_model_stat(w, owner, d, key)
    }

    fn settle_exile_air_crew_change(
        &self,
        w: &mut World,
        wing: u32,
        batches: &[(Option<u32>, u32, u32)],
        return_removed: bool,
    ) -> Result<(), String> {
        crate::sim::exile_air::settle_exile_air_crew_change(w, wing, batches, return_removed)
    }

    fn award_lend_lease_use(&self, w: &mut World, owner: CountryId, kind: crate::sim::EquipmentType, amount: f64) {
        crate::sim::lend_lease_experience::award_lend_lease_use(w, owner, kind, amount);
    }

    fn award_named_lend_lease_use(&self, w: &mut World, sender: CountryId, kind: crate::sim::EquipmentType, amount: f64) {
        crate::sim::lend_lease_experience::award_named_lend_lease_use(w, sender, kind, amount);
    }

    fn anonymous_equipment_reward_stats(&self, w: &World, owner: CountryId, equipment: &str, categories: &[String]) -> [f64; 4] {
        let snapshot = crate::sim::equipment_bonuses::equipment_reward_snapshot(w, owner, equipment, categories, None, true);
        [snapshot.bonus("air_attack"), snapshot.bonus("air_defence"), snapshot.bonus("air_agility"), snapshot.bonus("maximum_speed")]
    }

    fn record_air_combat_intel(&self, w: &mut World, observer: u16, target: u16, planes: u32) {
        crate::sim::intel_sources::record_air_combat_intel(w, observer, target, planes);
    }

    fn trace_air_combat_settlement(&self, _w: &World, _owner: CountryId, _msg: &dyn Fn() -> String) {
        #[cfg(any(test, feature = "test-support"))]
        crate::sim::air_combat::loss_witness::trace_settlement(_w as *const World as usize, _owner, _msg);
    }

    fn record_air_combat_bomber_loss(&self, _w: &mut World, _owner: CountryId, _count: u32) {
        #[cfg(any(test, feature = "test-support"))]
        crate::sim::air_combat::loss_witness::record_bomber_loss(_w as *const World as usize, _owner, _count);
    }

    fn coordinated_strikes_hour(&self, w: &mut World, hour: u64) {
        crate::sim::intel_operation_effects::coordinated_strikes_hour(w, hour);
    }

    fn record_air_support_probe(&self, _w: &mut World, _hour: u64) {
        #[cfg(any(test, feature = "test-support"))]
        if let Some((owner, province)) = _w.air.hour_runtime.support_probe {
            let support =
                crate::sim::aircraft_designs::aircraft_ground_support_at(_w, CountryId(owner), province as usize, (_hour % 24) as u32);
            _w.air.hour_runtime.support_samples.push((_hour, support));
        }
    }

    fn raid_unit_busy(&self, w: &World, unit: aoww_world::state::raids::RaidUnit) -> bool {
        crate::sim::raids::setup::raid_unit_busy(w, unit)
    }

    fn army_ability_hour(&self, w: &World) -> u64 {
        crate::sim::army_abilities::army_ability_hour(w)
    }

    fn detach_from_plans(&self, w: &mut World, owner: CountryId, divisions: &[u32]) {
        crate::sim::battle_plan::detach_from_plans(w, owner, divisions);
    }

    fn reconcile_equipment_deficits(&self, w: &mut World) {
        crate::sim::equipment_readiness::reconcile_equipment_deficits(w);
    }

    fn reconcile_named_divisions(&self, w: &mut World) {
        crate::sim::equipment_inventory::reconcile_named_divisions(w);
    }

    fn division_equipment_held(&self, w: &World, division: &crate::sim::Division) -> Vec<i64> {
        crate::sim::equipment_readiness::division_equipment_held(w, division).into_iter().collect()
    }

    fn lose_division_equipment_reconciled(&self, w: &mut World, division: u32, kind: usize, count: i64) {
        let _ = crate::sim::equipment_readiness::lose_division_equipment_reconciled(w, division, kind, count, None);
    }

    fn exile_starting_wing_experience(&self, w: &World, owner: CountryId) -> u32 {
        crate::sim::exile::exile_starting_wing_experience(w, owner).into()
    }

    fn prepare_active_air_unit_mastery(&self, w: &World, hours: u32, unblocked: &[Option<(u32, u8)>]) -> Box<dyn std::any::Any + Send> {
        Box::new(crate::sim::branch_doctrine_mastery::prepare_active_air_unit_mastery_assessed(w, hours, unblocked))
    }

    fn settle_air_unit_mastery(
        &self,
        w: &mut World,
        mastery: Box<dyn std::any::Any>,
        contacts: &aoww_sim_naval_air::air_operations::AirOwnerContacts,
        accepted_zones: &std::collections::BTreeSet<u16>,
    ) {
        if let Ok(rows) = mastery.downcast::<Vec<crate::sim::branch_doctrine_mastery::BranchMasteryContribution>>() {
            let filtered: Vec<_> = rows.into_iter().filter(|r| contacts.participates(r.zone, CountryId(r.owner))).collect();
            crate::sim::branch_doctrine_mastery::settle_branch_unit_mastery(w, &filtered, accepted_zones);
        }
    }

    fn reconcile_lend_lease_origins(&self, w: &mut World) {
        crate::sim::lend_lease_experience::reconcile_lend_lease_origins(w);
    }

    fn loss_hub_trucks(&self, w: &mut World, province: u32, losses: u32) -> u32 {
        aoww_types::cast::to_u32(crate::sim::hub_trucks::loss_hub_trucks(w, province, losses.into()).max(0))
    }

    fn live_hub_trucks_at(&self, w: &World, province: u32) -> u32 {
        aoww_types::cast::to_u32(crate::sim::hub_trucks::live_hub_trucks_at(w, province).max(0))
    }

    fn spill_logistics_railway_damage(&self, w: &mut World, target: usize, victim: CountryId, day: u32, zone: usize, added: u64) {
        crate::sim::supply::railway::spill_logistics_railway_damage(w, target, victim, day, zone, added);
    }

    fn take_train_stock(&self, w: &mut World, owner: CountryId, losses: i64) {
        let _ = crate::sim::train_inventory::take_train_stock(w, owner, losses);
    }

    fn record_naval_combat_intel(
        &self,
        w: &mut World,
        raider: u16,
        target: u16,
        a: u32,
        b: u32,
        c: u32,
        d: u32,
        e: u32,
        trade: u32,
        transfer: u32,
    ) {
        crate::sim::intel_sources::record_naval_combat_intel(w, raider, target, a, b, c, d, e, trade, transfer);
    }

    fn prepare_navy_fuel_buffers(&self, w: &mut World, hour: u64) {
        crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(w, hour);
    }

    fn fleet_ref_fuel_ratio(&self, w: &World, fleet: &crate::sim::Fleet) -> u16 {
        crate::sim::unit_fuel::types::naval_design_fuel_with(w, |designs| {
            crate::sim::unit_fuel::ratios::fleet_ref_fuel_ratio_with(w, fleet, designs)
        })
    }

    fn fleet_mission_fuel_ratios(&self, w: &World, fleets: &[crate::sim::Fleet]) -> Vec<u16> {
        aoww_sim_land::unit_fuel::ratios::fleet_mission_fuel_ratios(w, &crate::sim::land_host::CORE_LAND_HOST, fleets)
    }

    fn record_naval_air_intel(&self, w: &mut World, observer: u16, target: u16, internal: u32, external: u32) {
        crate::sim::intel_sources::record_naval_air_intel(w, observer, target, internal, external);
    }

    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
    }

    fn settle_naval_ship_fuel_event(&self, w: &mut World, ships: &[u64], hour: u64, combat: bool) {
        crate::sim::unit_fuel::activity::settle_naval_ship_fuel_event(w, ships, hour, combat);
    }

    fn settle_naval_unit_mastery(&self, w: &mut World, exposure: &[(u64, u32, bool)], air: bool, zones: &std::collections::BTreeSet<u16>) {
        let mastery = crate::sim::branch_doctrine_mastery::prepare_naval_unit_mastery(w, exposure, air);
        crate::sim::branch_doctrine_mastery::settle_branch_unit_mastery(w, &mastery, zones);
    }

    fn naval_mission_mastery_factor(&self, w: &World, mission: crate::sim::NavalMission) -> f64 {
        crate::sim::branch_doctrine_mastery::naval_mission_mastery_factor(w, mission)
    }

    fn prepare_active_naval_mission_mastery(&self, w: &World, hours: u32) -> Option<Box<dyn std::any::Any>> {
        let rows = crate::sim::branch_doctrine_mastery::prepare_active_naval_mission_mastery(w, hours);
        (!rows.is_empty()).then(|| Box::new(rows) as Box<dyn std::any::Any>)
    }

    fn prepare_naval_unit_mastery(&self, w: &World, exposure: &[(u64, u32, bool)], air: bool) -> Option<Box<dyn std::any::Any>> {
        let rows = crate::sim::branch_doctrine_mastery::prepare_naval_unit_mastery(w, exposure, air);
        (!rows.is_empty()).then(|| Box::new(rows) as Box<dyn std::any::Any>)
    }

    fn settle_prepared_branch_unit_mastery(
        &self,
        w: &mut World,
        mastery: Box<dyn std::any::Any>,
        accepted: Option<&std::collections::BTreeSet<u16>>,
        excluded: &std::collections::BTreeSet<u16>,
    ) {
        if let Ok(rows) = mastery.downcast::<Vec<crate::sim::branch_doctrine_mastery::BranchMasteryContribution>>() {
            if let Some(accepted) = accepted {
                crate::sim::branch_doctrine_mastery::settle_branch_unit_mastery(w, &rows, accepted);
            } else {
                let derived = rows.iter().map(|r| r.zone).filter(|z| !excluded.contains(z)).collect();
                crate::sim::branch_doctrine_mastery::settle_branch_unit_mastery(w, &rows, &derived);
            }
        }
    }

    fn division_amphibious_movement(&self, w: &World, division: &crate::sim::Division) -> f32 {
        crate::sim::equipment_combat::division_combat(w, division).map_or(0.0, |c| c.special.amphibious_movement)
    }

    fn add_active_army_ability_modifiers(
        &self,
        w: &World,
        mods: &mut crate::modifiers::CountryMods,
        division: &crate::sim::Division,
        keys: &[&str],
        _hour: u64,
    ) {
        crate::sim::army_abilities::add_active_army_ability_modifiers(w, mods, division, keys);
    }

    fn add_deployed_hq_modifiers(
        &self,
        w: &World,
        mods: &mut crate::modifiers::CountryMods,
        division: &crate::sim::Division,
        keys: &[&str],
        hour: u64,
    ) {
        crate::sim::army_hq::add_deployed_hq_modifiers(w, mods, division, keys, hour);
    }

    fn intel_network_state_modifier_value(&self, w: &World, target: CountryId, state: usize, key: &str) -> Option<f64> {
        crate::sim::intel_networks::intel_network_state_modifier_value(w, target.raw(), state, key)
    }

    fn state_scope_modifier_value(&self, w: &World, owner: CountryId, state: usize, key: &str) -> Option<f64> {
        crate::script::variables::world::state_scope_modifier_value(w, owner, state, key)
    }

    fn unit_leader_has_trait(&self, w: &World, ch: u32, name: &str) -> bool {
        crate::sim::character_traits::unit_leader_has_trait(w, ch, name)
    }

    fn sea_trade_route(&self, w: &World, owner: CountryId, seller: CountryId) -> Option<crate::sea_route::SeaRoute> {
        crate::sim::trade::sea_trade_route(w, owner, seller)
    }

    fn deal_convoy_need(&self, w: &World, owner: CountryId, deal: &aoww_economy::trade::Trade) -> f32 {
        crate::sim::trade::deal_convoy_need(w, owner, deal)
    }

    fn add_branch_experience(&self, w: &mut World, country: CountryId, air: bool, amount: f64) {
        crate::sim::branch_experience::add_branch_experience(w, country, air, amount);
    }

    fn log_diag(&self, msg: &str) {
        diag!("{msg}");
    }
}
