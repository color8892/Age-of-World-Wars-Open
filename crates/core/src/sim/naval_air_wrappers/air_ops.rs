pub mod air_training {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirWing, Bin, CountryId, World};
    pub use aoww_sim_naval_air::AirMissionAssessment;
    pub use aoww_sim_naval_air::air_training::AirWingFlight;

    pub fn air_wing_xp(w: &World, wing: u32) -> f64 {
        aoww_sim_naval_air::air_training::air_wing_xp(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub fn air_wing_level(w: &World, wing: u32) -> u8 {
        aoww_sim_naval_air::air_training::air_wing_level(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub fn air_mission_fuel(w: &World, wing: &AirWing, sorties: u32) -> Option<f64> {
        aoww_sim_naval_air::air_training::air_mission_fuel(w, &CORE_NAVAL_AIR_HOST, wing, sorties)
    }

    pub(crate) fn reconcile_air_wing_pilots(world: &mut World) {
        aoww_sim_naval_air::air_training::reconcile_air_wing_pilots(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn award_cas_allocations(w: &mut World, damage: &[crate::sim::combat::CasDamage]) {
        let mut wings = std::collections::BTreeMap::<u32, (f64, Vec<crate::sim::combat::CasAllocation>)>::new();
        for hit in damage {
            for allocation in &hit.allocated {
                let row = wings.entry(allocation.wing).or_default();
                row.0 += allocation.planes;
                row.1.push(allocation.clone());
            }
        }
        let d = &w.st.defines;
        let unit = d.air_field_experience_scale as f64 * d.air_field_experience_factor as f64 * d.lend_lease_air_experience_scale as f64;
        for (wing, (flown, batches)) in wings {
            let Some((owner, fraction)) = aoww_sim_naval_air::air_training::award_cas_wing_flight(w, &CORE_NAVAL_AIR_HOST, wing, flown)
            else {
                continue;
            };
            for batch in batches {
                crate::sim::lend_lease_experience::award_lend_lease_use(w, CountryId(owner), batch.kind, unit * batch.anonymous * fraction);
                for (sender, planes) in batch.donors {
                    crate::sim::lend_lease_experience::award_named_lend_lease_use(
                        w,
                        CountryId(sender),
                        batch.kind,
                        unit * planes * fraction,
                    );
                }
            }
        }
    }

    pub(crate) fn air_flight_assessment(w: &World, wing: &AirWing) -> AirMissionAssessment {
        aoww_sim_naval_air::air_training::air_flight_assessment(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub(crate) fn state_air_flights(world: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_training::state_air_flights(world, b);
    }
}

pub mod air_operations {
    #[cfg(feature = "test-support")]
    pub(crate) fn air_mission_base_assessment(w: &World, wing: &AirWing) -> AirMissionAssessment {
        aoww_sim_naval_air::air_operations::air_mission_base_assessment(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    #[cfg(any(test, feature = "test-support"))]
    use crate::sim::AirWingType;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirMission, AirWing, CommandError, CountryId, Static, World};
    pub(crate) use aoww_sim_naval_air::air_operations::owned_wing_slot;
    pub use aoww_sim_naval_air::air_operations::{
        AIR_MIN_OVERLAP_SHARE, AirMissionBatchCache, AirOwnerContacts, base_location, daily_night_fraction, is_night, reaches,
    };
    pub use aoww_sim_naval_air::{AirMissionAssessment, AirMissionBlock};

    #[cfg(feature = "test-support")]
    pub(crate) fn daily_night_effect(night_factor: f32, night_fraction: f64) -> f64 {
        1.0 - night_fraction * (1.0 - night_factor.clamp(0.0, 1.0) as f64)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn range_px(st: &Static, kind: AirWingType) -> f32 {
        aoww_sim_naval_air::aircraft_designs::air_range_px(st, kind)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn reaches_with(st: &Static, kind: AirWingType, base: u16, province: usize, factor: f32) -> bool {
        aoww_sim_naval_air::aircraft_designs::air_reaches_with(st, kind, base, province, factor)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn province_weight(st: &Static, p: usize) -> u64 {
        if st.map.defs.get(p).is_none_or(|d| d.kind == crate::sim::ProvKind::Unknown) {
            return 0;
        }
        st.map.pixel_count.get(p).copied().unwrap_or(0) as u64
    }

    pub fn air_mission_order_error(
        w: &World,
        owner: CountryId,
        wing_id: u32,
        mission: AirMission,
        target_zone: Option<u16>,
    ) -> Option<CommandError> {
        aoww_sim_naval_air::air_operations::air_mission_order_error(w, &CORE_NAVAL_AIR_HOST, owner, wing_id, mission, target_zone)
            .map(CommandError::from)
    }

    pub fn air_mission_assessment(w: &World, wing: &AirWing) -> AirMissionAssessment {
        aoww_sim_naval_air::air_operations::air_mission_assessment(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn air_zone_coverage(w: &World, kind: crate::sim::AirWingType, base: u16, zone: u16) -> f64 {
        aoww_sim_naval_air::air_operations::air_zone_coverage(w, kind, base, zone)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn air_owner_contacts(world: &World) -> AirOwnerContacts {
        aoww_sim_naval_air::air_operations::air_owner_contacts(world, &CORE_NAVAL_AIR_HOST)
    }

    pub(crate) fn refresh_air_wing_efficiency(world: &mut World, id: u32) {
        aoww_sim_naval_air::air_operations::refresh_air_wing_efficiency(world, &CORE_NAVAL_AIR_HOST, id);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn air_strike_reaches_state(world: &World, owner: CountryId, zone: u16, mission: AirMission, state: usize) -> bool {
        aoww_sim_naval_air::air_operations::air_strike_reaches_state(world, &CORE_NAVAL_AIR_HOST, owner, zone, mission, state)
    }

    pub(crate) fn cas_sorties_at(st: &Static, wings: &[AirWing], province: usize, owner: CountryId, hour: u32) -> f32 {
        aoww_sim_naval_air::air_operations::cas_sorties_at(st, wings, province, owner, hour)
    }
}

pub(crate) mod air_hour_runtime {
    #[cfg(any(test, feature = "test-support"))]
    pub use aoww_sim_naval_air::air_hour_runtime::air_combat_interval;
    pub use aoww_sim_naval_air::air_hour_runtime::{
        air_batch_mission_completion, air_cas_attack_allowed, air_hour_now, air_hour_wing_combat_allowed, air_hour_zone_allowed,
        air_hourly_work, clear_air_hour_country, reconcile_air_hour_identities, state_air_hour_runtime,
    };
}

pub(crate) mod airborne_flight {
    use crate::sim::CountryId;
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    pub use aoww_sim_naval_air::airborne_flight::{cancel_airborne_flight, division_in_airborne_transit};

    pub(crate) fn validate_airborne_runtime_actual(world: &World) -> bool {
        aoww_sim_naval_air::airborne_flight::validate_airborne_runtime_actual(world)
    }

    pub(crate) fn clear_airborne_country(world: &mut World, owner: CountryId) {
        aoww_sim_naval_air::airborne_flight::clear_airborne_country(world, &CORE_NAVAL_AIR_HOST, owner);
    }
}

pub mod paradrop {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::world_commands::apply_statecraft_reporting;

    use crate::sim::{Command, CommandError, CountryId, Division, DivisionTemplate, ParadropCommand, World};
    pub use aoww_sim_naval_air::paradrop::{
        AirInvasion, AirPreparationClock, Lift, ParaDrop, ParadropPlan, air_invasion_cancel_available, air_invasion_target_eligibility,
        airborne_flight_cancel_available, paradrop_planes_required,
    };

    pub fn air_invasion_plan_days_left(w: &World, plan: &AirInvasion) -> u16 {
        aoww_sim_naval_air::paradrop::air_invasion_plan_days_left(w, &CORE_NAVAL_AIR_HOST, plan)
    }

    pub fn paradrop_air_route_allowed(world: &World, owner: CountryId, base_state: u16, target: usize) -> bool {
        aoww_sim_naval_air::paradrop::paradrop_air_route_allowed(world, &CORE_NAVAL_AIR_HOST, owner, base_state, target)
    }

    pub fn paradrop_planes_needed_for(w: &World, division: &Division, template: &DivisionTemplate) -> u32 {
        aoww_sim_naval_air::paradrop::paradrop_planes_needed_for(w, &CORE_NAVAL_AIR_HOST, division, template)
    }

    pub fn paradrop_km(w: &World, base_state: u16, target: usize) -> Option<f32> {
        aoww_sim_naval_air::paradrop::paradrop_km(w, base_state, target)
    }

    pub fn paradrop_plan(w: &World, owner: CountryId, division: u32, target: u32) -> Result<ParadropPlan, CommandError> {
        aoww_sim_naval_air::paradrop::paradrop_plan(w, &CORE_NAVAL_AIR_HOST, owner, division, target).map_err(CommandError::from)
    }

    pub fn paradrop_plan_reserved(
        world: &World,
        owner: CountryId,
        division: u32,
        target: u32,
        reserved: &std::collections::BTreeSet<u32>,
    ) -> Result<ParadropPlan, aoww_types::ParadropError> {
        aoww_sim_naval_air::paradrop::paradrop_plan_reserved(world, &CORE_NAVAL_AIR_HOST, owner, division, target, reserved)
    }

    pub fn air_invasion_prepare_days_for(w: &World, owner: CountryId, divisions: &[u32]) -> u16 {
        aoww_sim_naval_air::paradrop::air_invasion_prepare_days_for(w, &CORE_NAVAL_AIR_HOST, owner, divisions)
    }

    pub fn create_air_invasion(w: &mut World, owner: CountryId, target: u32, divisions: &[u32]) -> Result<u32, CommandError> {
        aoww_sim_naval_air::paradrop::create_air_invasion(w, &CORE_NAVAL_AIR_HOST, owner, target, divisions).map_err(CommandError::from)
    }

    pub fn execute_air_invasion(w: &mut World, owner: CountryId, plan: u32) -> Result<(u32, u32), CommandError> {
        aoww_sim_naval_air::paradrop::execute_air_invasion(w, &CORE_NAVAL_AIR_HOST, owner, plan).map_err(CommandError::from)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn paradrop_modifiers(w: &World, division: &Division) -> crate::modifiers::CountryMods {
        paradrop_modifiers_at(w, division, crate::sim::army_abilities::army_ability_hour(w))
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn paradrop_modifiers_at(w: &World, division: &Division, hour: u64) -> crate::modifiers::CountryMods {
        aoww_sim_naval_air::paradrop::paradrop_modifiers_at(w, &CORE_NAVAL_AIR_HOST, division, hour)
    }

    pub(in crate::sim) fn paradrop_air_route_provinces(w: &World, base_state: u16, target: usize) -> Option<Vec<usize>> {
        aoww_sim_naval_air::paradrop::paradrop_air_route_provinces(w, base_state, target)
    }

    pub(crate) fn cancel_airborne_flight_command(w: &mut World, owner: CountryId, flight: u64) -> Result<(), CommandError> {
        aoww_sim_naval_air::paradrop::cancel_airborne_flight_command(w, &CORE_NAVAL_AIR_HOST, owner, flight).map_err(CommandError::from)
    }

    pub(in crate::sim) fn apply_paradrop(w: &mut World, cmd: &ParadropCommand) -> Result<(), CommandError> {
        match cmd {
            ParadropCommand::Paradrop { .. }
            | ParadropCommand::CreateAirInvasion { .. }
            | ParadropCommand::ExecuteAirInvasion { .. }
            | ParadropCommand::CancelAirInvasion { .. }
            | ParadropCommand::SetAirInvasionTransports { .. } => apply_statecraft_reporting(w, &Command::Paradrop(cmd.clone())),
        }
    }

    pub(in crate::sim) fn drop_division(w: &mut World, owner: CountryId, division: u32, target: u32, plan: &ParadropPlan) -> bool {
        aoww_sim_naval_air::paradrop::drop_division(w, &CORE_NAVAL_AIR_HOST, owner, division, target, plan)
    }

    pub(crate) fn advance_air_invasion_preparation(w: &mut World, hour: u64) {
        aoww_sim_naval_air::paradrop::advance_air_invasion_preparation(w, &CORE_NAVAL_AIR_HOST, hour);
    }

    pub(crate) fn designate_airborne_transports(world: &mut World, owner: CountryId, plan: u32, wings: &[u32]) -> Result<(), CommandError> {
        aoww_sim_naval_air::paradrop::designate_airborne_transports(world, owner, plan, wings).map_err(CommandError::from)
    }

    pub(in crate::sim) fn tick_paradrops(world: &mut World) {
        aoww_sim_naval_air::paradrop::tick_paradrops(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn state_paradrops(world: &mut World, b: &mut crate::sim::Bin) {
        aoww_sim_naval_air::paradrop::state_paradrops(world, &CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod transport_planes {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirWing, World};
    pub use aoww_sim_naval_air::transport_planes::{TransportSortie, airborne_transport_wing_reserved, state_transports};

    pub fn transport_base_available(w: &World, wing: &AirWing) -> bool {
        aoww_sim_naval_air::transport_planes::transport_base_available(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub fn transport_planes_in_range(w: &World, wing: &AirWing, target: usize) -> u32 {
        aoww_sim_naval_air::transport_planes::transport_planes_in_range(w, &CORE_NAVAL_AIR_HOST, wing, target)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn transport_cruise_speed(w: &World, wing: &AirWing) -> Option<f64> {
        aoww_sim_naval_air::transport_planes::transport_cruise_speed(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn transport_cruise_speed_to(w: &World, wing: &AirWing, target: usize) -> Option<f64> {
        aoww_sim_naval_air::transport_planes::transport_cruise_speed_to(w, &CORE_NAVAL_AIR_HOST, wing, target)
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod kamikaze {
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    pub(in crate::sim) fn kamikaze_strikes(world: &mut World) {
        aoww_sim_naval_air::kamikaze::kamikaze_strikes(world, &CORE_NAVAL_AIR_HOST);
    }
}

pub(crate) mod training_missions {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};

    pub(in crate::sim) fn tick_training_missions(w: &mut World) {
        aoww_sim_naval_air::training_missions::tick_training_missions(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(in crate::sim) fn state_army_training_divisions(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::training_missions::state_army_training_divisions(w, b);
    }
}
