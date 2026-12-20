use super::CoreAiHost;
use crate::sim::{Command, CountryId, World};
use aoww_ai_api::AiJointOrder;
use aoww_ai_api::AiOperationsHost;
use aoww_data::map::AirBaseLocation;
use aoww_logistics::shipments::SeaRoute;
use aoww_navy::naval_invasion::{NavalInvasion, Sailing};
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::state::paradrop::AirInvasion;
use aoww_world::types::{AirMission, AirWing, AirWingType, Division, Fleet};

impl AiOperationsHost for CoreAiHost {
    fn is_port_of(&self, w: &World, province: usize, owner: CountryId) -> bool {
        crate::sim::air_navy::is_port_of(w, province, owner)
    }

    fn is_air_base_of(&self, w: &World, base: usize, owner: CountryId) -> bool {
        crate::sim::air_navy::is_air_base_of(w, base, owner)
    }

    fn air_base_location(&self, w: &World, state: usize) -> Option<AirBaseLocation> {
        crate::sim::raids::setup::air_base_location(w, state)
    }

    fn naval_base_provinces(&self, w: &World) -> Vec<u32> {
        crate::sim::logistics_runtime::naval_base_provinces(w)
    }

    fn division_in_airborne_transit(&self, w: &World, division: u32) -> bool {
        crate::sim::airborne_flight::division_in_airborne_transit(w, division)
    }

    fn division_at_sea(&self, w: &World, division: u32) -> bool {
        crate::sim::naval_invasion::division_at_sea(w, division)
    }

    fn raid_wing_busy(&self, w: &World, wing_id: u32) -> bool {
        crate::sim::raids::setup::raid_unit_busy(w, crate::sim::raids::RaidUnit { kind: crate::sim::raids::RaidUnit::WING, id: wing_id })
    }

    fn raid_division_busy(&self, w: &World, division_id: u32) -> bool {
        crate::sim::raids::setup::raid_unit_busy(
            w,
            crate::sim::raids::RaidUnit { kind: crate::sim::raids::RaidUnit::DIVISION, id: division_id },
        )
    }

    fn raid_ship_busy(&self, w: &World, ship_id: u64) -> bool {
        crate::sim::raid_origins::raid_ship_busy(w, ship_id)
    }

    fn transport_base_available(&self, w: &World, wing: &AirWing) -> bool {
        crate::sim::transport_planes::transport_base_available(w, wing)
    }

    fn airborne_transport_wing_reserved(&self, w: &World, wing_id: u32) -> bool {
        crate::sim::transport_planes::airborne_transport_wing_reserved(w, wing_id)
    }

    fn transport_planes_in_range(&self, w: &World, wing: &AirWing, target: usize) -> u32 {
        crate::sim::transport_planes::transport_planes_in_range(w, wing, target)
    }

    fn paradrop_km(&self, w: &World, base_state: u16, target: usize) -> Option<f64> {
        crate::sim::paradrop::paradrop_km(w, base_state, target).map(f64::from)
    }

    fn paradrop_planes_needed_for(&self, w: &World, d: &Division, t: &DivisionTemplate) -> u32 {
        crate::sim::paradrop::paradrop_planes_needed_for(w, d, t)
    }

    fn paradrop_planes_required(&self, w: &World, t: &DivisionTemplate) -> u32 {
        crate::sim::paradrop::paradrop_planes_required(w, t)
    }

    fn paradrop_air_route_provinces(&self, w: &World, base_state: u16, target: usize) -> Option<Vec<usize>> {
        crate::sim::paradrop::paradrop_air_route_provinces(w, base_state, target)
    }

    fn airborne_equipment_available(&self, w: &World, owner: CountryId, existing: Option<u8>, draft: &DivisionTemplate) -> bool {
        let c = owner.index();
        let requirements = draft.equipment_costs_from(&w.st.unit_data);
        let kinds = crate::sim::equipment_inventory::named_equipment_kinds(w);
        let (Some(stock), Some(captured), Some(named_stock), Some(named_captured)) = (
            w.equipment.stockpiles.get(c),
            w.equipment.captured.get(c),
            w.equipment.named_inventory.stock.get(c),
            w.equipment.named_inventory.captured.get(c),
        ) else {
            return false;
        };
        !requirements.iter().enumerate().any(|(kind, &n)| {
            if let Some(index) = existing {
                crate::sim::equipment_refit::template_equipment_available(w, c, index, kind, false) < n
            } else {
                crate::sim::equipment_refit::available(
                    stock,
                    captured,
                    named_stock,
                    named_captured,
                    &kinds,
                    kind,
                    false,
                    &crate::sim::equipment_refit::eligible_models(w, draft, kind),
                    None,
                ) < n
            }
        })
    }

    fn special_forces_change_allowed(&self, w: &World, owner: CountryId, sf_delta: i64, other_delta: i64) -> bool {
        crate::sim::special_forces::special_forces_change_allowed(w, owner, sf_delta, other_delta)
    }

    fn create_division_template(&self, w: &mut World, owner: CountryId, template: DivisionTemplate) -> Result<(), String> {
        crate::sim::cmd_army::apply_army(w, &crate::sim::ArmyCommand::CreateTemplate { owner, template }).map_err(|e| e.to_string())
    }

    fn country_training_days(&self, w: &World, owner: CountryId, t: &DivisionTemplate) -> u16 {
        crate::sim::division_template::country_training_days(w, owner.index(), t)
    }

    fn recruit_division(&self, w: &mut World, owner: CountryId, template: u8, count: u16) -> Result<(), String> {
        crate::sim::cmd_economy::apply_economy(w, &crate::sim::EconomyCommand::Recruit { owner, template, count })
            .map_err(|e| e.to_string())
    }

    fn create_air_invasion(&self, w: &mut World, owner: CountryId, target: u32, divisions: &[u32]) -> Result<u32, String> {
        crate::sim::paradrop::create_air_invasion(w, owner, target, divisions).map_err(|e| e.to_string())
    }

    fn designate_airborne_transports(&self, w: &mut World, owner: CountryId, plan_id: u32, wings: &[u32]) -> Result<(), String> {
        crate::sim::paradrop::designate_airborne_transports(w, owner, plan_id, wings).map_err(|e| e.to_string())
    }

    fn air_invasion_plan_days_left(&self, w: &World, plan: &AirInvasion) -> u32 {
        crate::sim::paradrop::air_invasion_plan_days_left(w, plan).into()
    }

    fn execute_air_invasion(&self, w: &mut World, owner: CountryId, plan_id: u32) -> Result<(), String> {
        crate::sim::paradrop::execute_air_invasion(w, owner, plan_id).map(|_| ()).map_err(|e| e.to_string())
    }

    fn naval_km(&self, w: &World, from: usize, to: usize) -> f64 {
        crate::sim::naval_invasion::naval_km(w, from, to).into()
    }

    fn sailing_route(&self, w: &World, sailing: &Sailing) -> Option<SeaRoute> {
        crate::sim::naval_invasion::sailing_route(w, sailing)
    }

    fn find_each_sea_routes(&self, w: &World, owner: CountryId, from: &[u32], targets: &[u32]) -> Vec<Option<SeaRoute>> {
        crate::sea_route::find_each_with(&w.st.map, from, targets, |a, b| crate::sim::sea_access::sea_edge_allowed(w, owner, a, b, true))
    }

    fn has_sea_navigation(&self, w: &World, owner: CountryId, from: u32, targets: &[u32]) -> bool {
        crate::sea_route::find_navigation(&w.st.map, from, targets, |a, b| crate::sim::sea_access::sea_edge_allowed(w, owner, a, b, true))
            .is_some()
    }

    fn detach_from_plans(&self, w: &mut World, owner: CountryId, ids: &[u32]) {
        crate::sim::battle_plan::detach_from_plans(w, owner, ids);
    }

    fn create_naval_invasion(&self, w: &mut World, owner: CountryId, target: u32, divisions: &[u32]) -> Result<u32, String> {
        crate::sim::naval_invasion::create_naval_invasion(w, owner, target, divisions).map_err(|e| e.to_string())
    }

    fn execute_naval_invasion(&self, w: &mut World, owner: CountryId, plan_id: u32) -> Result<(), String> {
        crate::sim::naval_invasion::execute_naval_invasion(w, owner, plan_id).map(|_| ()).map_err(|e| e.to_string())
    }

    fn naval_invasion_plan_days_left(&self, w: &World, plan: &NavalInvasion) -> u32 {
        crate::sim::naval_invasion::naval_invasion_plan_days_left(w, plan).into()
    }

    fn naval_invasion_assess_launch_no_sea_control(&self, w: &World, owner: CountryId, target: u32, divisions: &[u32]) -> bool {
        crate::sim::naval_invasion::naval_invasion_assess_launch(w, owner, target, divisions, 0).0
            == Some(aoww_types::NavalInvasionError::NoSeaControl)
    }

    fn naval_invasion_free_convoys(&self, w: &World, owner: CountryId) -> i64 {
        crate::sim::naval_invasion::naval_invasion_free_convoys(w, owner)
    }

    fn naval_invasion_division_cap(&self, w: &World, owner: CountryId) -> u32 {
        crate::sim::naval_invasion::naval_invasion_division_cap(w, owner)
    }

    fn naval_invasion_capacity(&self, w: &World, owner: CountryId) -> u64 {
        crate::sim::naval_invasion::naval_invasion_capacity(w, owner)
    }

    fn naval_invasion_convoys_for_template(&self, w: &World, owner: CountryId, t: &DivisionTemplate) -> u32 {
        crate::sim::naval_invasion::naval_invasion_convoys_for_template(w, owner, t)
    }

    fn invasion_sea_control(&self, w: &World, owner: CountryId, route: &SeaRoute) -> bool {
        crate::sim::sea_access::invasion_sea_control(w, owner, route)
    }

    fn invasion_control_batch<'a>(&'a self, w: &'a World, owner: CountryId) -> Box<dyn FnMut(&SeaRoute) -> bool + 'a> {
        Box::new(aoww_sim_naval_air::sea_access::invasion_control_batch(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, owner))
    }

    fn sea_edge_allowed(&self, w: &World, owner: CountryId, from: u32, to: u32, check_canals: bool) -> bool {
        crate::sim::sea_access::sea_edge_allowed(w, owner, from, to, check_canals)
    }

    fn convoy_route(&self, w: &World, owner: CountryId, ports: &[u32], targets: &[u32], allow_contested: bool) -> Option<SeaRoute> {
        crate::sim::sea_access::convoy_route(w, owner, ports, targets, allow_contested)
    }

    fn convoy_route_open(&self, w: &World, owner: CountryId, route: &SeaRoute, army: bool) -> bool {
        crate::sim::sea_access::convoy_route_open(w, owner, route, army)
    }

    fn sea_supply_deliveries(&self, w: &World) -> Vec<(u16, u32, u64)> {
        crate::sim::sea_supply::sea_supply_deliveries(w).into_iter().map(|(a, b, c)| (a, b, c as u64)).collect()
    }

    fn air_mission_assessment_sorties(&self, w: &World, wing: &AirWing) -> u32 {
        crate::sim::air_operations::air_mission_assessment(w, wing).sorties
    }

    fn sorties_where(&self, w: &World, keep: fn(&AirWing) -> bool) -> Vec<(u32, u32)> {
        let assessments = aoww_sim_naval_air::air_operations::air_mission_assessment_batch_where(
            w,
            &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST,
            keep,
        );
        w.air
            .wings
            .iter()
            .zip(assessments)
            .filter_map(|(wing, value)| {
                let count = value?.sorties;
                #[cfg(feature = "test-support")]
                assert_eq!(count, self.air_mission_assessment_sorties(w, wing));
                Some((wing.id, count))
            })
            .collect()
    }

    fn carrier_aircraft_base_available(&self, w: &World, wing: &AirWing) -> bool {
        crate::sim::carrier_aircraft::aircraft_base_available(w, wing)
    }

    fn carrier_recovery_busy(&self, w: &World, wing_id: u32) -> bool {
        crate::sim::carrier_recovery::carrier_recovery_busy(w, wing_id)
    }

    fn naval_ship_in_chase(&self, w: &World, ship_id: u64) -> bool {
        crate::sim::naval_condition::naval_ship_in_chase(w, ship_id)
    }

    fn naval_fleet_province(&self, w: &World, runtime: aoww_navy::naval_ship_runtime::FleetId) -> Option<u32> {
        crate::sim::naval_navigation::naval_fleet_province(w, runtime)
    }

    fn sea_zone_reached(&self, w: &World, fleet: &Fleet, zone: u16, range: &mut Option<f32>) -> bool {
        crate::sim::cmd_air_navy::sea_zone_reached(w, fleet, zone, range)
    }

    fn sea_zone_reached_in(&self, w: &World, fleet: &Fleet, zone_provinces: &[usize], range: &mut Option<f32>) -> bool {
        crate::sim::cmd_air_navy::sea_zone_reached_in(w, fleet, zone_provinces, range)
    }

    fn refit_fleet_locked(&self, w: &World, fleet_id: u32) -> bool {
        crate::sim::naval_refit_voyages::refit_fleet_locked(w, fleet_id)
    }

    fn naval_fleet_in_combat_hour(&self, w: &World, fleet: &Fleet, hour: u64) -> bool {
        crate::sim::unit_fuel::activity::naval_fleet_in_combat_hour(w, fleet, hour)
    }

    fn aircraft_wing_any_coverage(&self, w: &World, wing: &AirWing, provinces: &[usize]) -> bool {
        aoww_sim_naval_air::aircraft_designs::aircraft_wing_any_coverage(
            w,
            &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST,
            wing,
            provinces,
        )
    }

    fn aircraft_wing_range_bound_px2(&self, w: &World, wing: &AirWing) -> Option<f64> {
        aoww_sim_naval_air::aircraft_designs::aircraft_wing_range_bound_px2(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, wing)
    }

    fn aircraft_wing_total_coverage(&self, w: &World, wing: &AirWing, provinces: &[usize]) -> f64 {
        aoww_sim_naval_air::aircraft_designs::aircraft_wing_total_coverage(
            w,
            &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST,
            wing,
            provinces,
        )
    }

    fn air_mission_order_allowed(&self, w: &World, owner: CountryId, wing_id: u32, mission: AirMission, zone: Option<u16>) -> bool {
        crate::sim::air_operations::air_mission_order_error(w, owner, wing_id, mission, zone).is_none()
    }

    fn aircraft_wing_mission_supported(&self, w: &World, wing: &AirWing) -> Option<bool> {
        crate::sim::aircraft_designs::aircraft_wing_mission_supported(w, wing)
    }

    fn air_mission_allowed(&self, wing_type: AirWingType, mission: AirMission) -> bool {
        crate::sim::cmd_air_navy::air_mission_allowed(wing_type, mission)
    }

    fn apply_joint_orders(&self, w: &mut World, orders: &[AiJointOrder]) {
        let commands: Vec<Command> = orders
            .iter()
            .cloned()
            .filter_map(|order| {
                Some(match order {
                    AiJointOrder::DeployAirWing { owner, base_state, wing_type, count } => {
                        deploy_standing_by(w, owner, base_state, wing_type, count);
                        return None;
                    }
                    AiJointOrder::ExerciseDivisions { owner, divisions } => {
                        exercise_divisions(w, owner, divisions);
                        return None;
                    }
                    AiJointOrder::ReleaseDivisions { owner, divisions } => {
                        release_divisions(w, owner, &divisions);
                        return None;
                    }
                    AiJointOrder::StopExercise { owner } => {
                        let stop: Vec<Command> = w
                            .army_command
                            .armies
                            .iter()
                            .filter(|a| a.owner == owner.raw() && aoww_ai_api::is_exercise_army(a))
                            .map(|a| Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner, army_id: a.id }))
                            .collect();
                        let _ = crate::sim::world_commands::apply_commands(w, &stop);
                        return None;
                    }
                    AiJointOrder::SetFleetMission { owner, fleet_id, mission, target_zone } => {
                        Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission { owner, fleet_id, mission, target_zone })
                    }
                    AiJointOrder::RebaseAirWing { owner, wing_id, new_base_state } => {
                        Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing { owner, wing_id, new_base_state })
                    }
                    AiJointOrder::SetAirMission { owner, wing_id, mission, target_zone } => {
                        Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission { owner, wing_id, mission, target_zone })
                    }
                })
            })
            .collect();
        let _ = crate::sim::world_commands::apply_commands(w, &commands);
    }
}

/// The country's exercise army, if it has one.
fn exercise_army(w: &World, owner: CountryId) -> Option<u32> {
    w.army_command.armies.iter().find(|a| a.owner == owner.raw() && aoww_ai_api::is_exercise_army(a)).map(|a| a.id)
}

/// Army ids are u16 and 65535 means "no army": past this many made, no new exercise army is
/// started, so a long game cannot run the ids out.
const ARMY_ID_LIMIT: u32 = 60_000;

/// Puts the divisions into the country's exercise army (made if it has none) and starts the
/// exercise, in one batch. A refused command leaves the divisions where they were.
fn exercise_divisions(w: &mut World, owner: CountryId, divisions: Vec<u32>) {
    if divisions.is_empty() {
        return;
    }
    let army_id = match exercise_army(w, owner) {
        Some(id) => id,
        None if w.army_command.next_army_id < ARMY_ID_LIMIT => {
            let create = crate::sim::ArmyCommand::CreateArmy { owner, name: aoww_ai_api::EXERCISE_ARMY_NAME.to_owned() };
            let _ = crate::sim::world_commands::apply_commands(w, &[Command::Army(create)]);
            let Some(id) = w
                .army_command
                .armies
                .iter()
                .rev()
                .find(|a| a.owner == owner.raw() && a.name == aoww_ai_api::EXERCISE_ARMY_NAME)
                .map(|a| a.id)
            else {
                return;
            };
            id
        }
        None => return,
    };
    let add = crate::sim::ArmyCommand::AddToArmy { owner, army_id, divisions };
    let exercise = crate::sim::ArmyCommand::SetArmyExercise { owner, army_id, exercising: true };
    let _ = crate::sim::world_commands::apply_commands(w, &[Command::Army(add), Command::Army(exercise)]);
    if w.army_command.armies.iter().any(|a| a.id == army_id && a.divisions.is_empty()) {
        let _ = crate::sim::world_commands::apply_commands(w, &[Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner, army_id })]);
    }
}

/// Takes the divisions out of the exercise army and hands them back to the AI planners.
fn release_divisions(w: &mut World, owner: CountryId, divisions: &[u32]) {
    let Some(army_id) = exercise_army(w, owner) else { return };
    let remove = crate::sim::ArmyCommand::RemoveFromArmy { owner, divisions: divisions.to_vec() };
    let _ = crate::sim::world_commands::apply_commands(w, &[Command::Army(remove)]);
    for d in w.divisions.iter_mut().filter(|d| d.owner == owner && divisions.contains(&d.id) && d.army == aoww_types::NONE) {
        d.manual = false;
    }
    if w.army_command.armies.iter().any(|a| a.id == army_id && a.divisions.is_empty()) {
        let _ = crate::sim::world_commands::apply_commands(w, &[Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner, army_id })]);
    }
}

/// Forms the wing and takes it off its default mission, so it burns no fuel in peace. A refused
/// command leaves the planes in reserve.
fn deploy_standing_by(w: &mut World, owner: CountryId, base_state: u16, wing_type: AirWingType, count: u32) {
    let before = w.air.wings.len();
    let deploy = crate::sim::AirNavyCommand::DeployAirWing { owner, base_state, wing_type, count };
    let _ = crate::sim::world_commands::apply_commands(w, &[Command::AirNavy(deploy)]);
    let Some(wing_id) = w.air.wings.get(before).map(|a| a.id) else { return };
    let standby = crate::sim::AirNavyCommand::SetAirMission { owner, wing_id, mission: AirMission::None, target_zone: None };
    let _ = crate::sim::world_commands::apply_commands(w, &[Command::AirNavy(standby)]);
}
