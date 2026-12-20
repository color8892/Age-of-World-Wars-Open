use crate::aircraft_service_runtime::{AircraftServiceLedger, SortieBatch, SortieError};
#[cfg(any(test, feature = "test-support"))]
use crate::aircraft_service_runtime::{ModelIssue, ServiceStats};
#[cfg(any(test, feature = "test-support"))]
use crate::sim::AirMission;
use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
use crate::sim::{AirWing, World, air_combat};
pub use aoww_sim_naval_air::aircraft_service::{
    DESIGN_EVALUATIONS, ModelSource, REPRESENTATIVE_CACHE, RepresentativeCache, RepresentativeDesign, RepresentativeRow,
    RepresentativeRows, SERVICE_SOURCE_ROLES, SOURCE_EVALUATIONS, aircraft_origin_flight, cached_representative_design, equipment_role,
    representative_design, role_index, service_role,
};

pub(in crate::sim) fn commit_aircraft_service_with_crew(
    world: &mut World,
    ledger: AircraftServiceLedger,
    return_removed: bool,
) -> Result<(), String> {
    aoww_sim_naval_air::aircraft_service::commit_aircraft_service_with_crew(world, &CORE_NAVAL_AIR_HOST, ledger, return_removed)
}

pub(in crate::sim) fn aircraft_sortie_batches(
    w: &World,
    ledger: &AircraftServiceLedger,
    src: &impl aoww_air_service::ServiceModelSource,
    wing: &AirWing,
    sorties: u32,
    efficiency: u8,
) -> Result<Vec<SortieBatch>, SortieError> {
    aoww_sim_naval_air::aircraft_service::aircraft_sortie_batches(w, &CORE_NAVAL_AIR_HOST, ledger, src, wing, sorties, efficiency)
}

pub(in crate::sim) fn aircraft_combat_group_role(w: &World, wing: &AirWing) -> Option<air_combat::GroupRole> {
    aoww_sim_naval_air::aircraft_service::aircraft_combat_group_role(w, &CORE_NAVAL_AIR_HOST, wing)
}

#[cfg(any(test, feature = "test-support"))]
pub fn aircraft_active_service_stats(w: &World, model: u32, mission: AirMission) -> Result<ServiceStats, ModelIssue> {
    aoww_sim_naval_air::aircraft_service::aircraft_active_service_stats(w, &CORE_NAVAL_AIR_HOST, model, mission)
}

#[cfg(any(feature = "test-support", all(test, feature = "real-data-tests")))]
pub(in crate::sim) fn service_source(w: &World) -> ModelSource {
    aoww_sim_naval_air::aircraft_service::service_source(w, &CORE_NAVAL_AIR_HOST)
}

pub mod operations {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{CountryId, EquipmentType, World};

    pub(crate) fn full_aircraft_batch_properties_valid(w: &World) -> bool {
        aoww_sim_naval_air::aircraft_service::operations::full_aircraft_batch_properties_valid(w, &CORE_NAVAL_AIR_HOST)
    }

    pub(in crate::sim) fn aircraft_origins_valid(w: &World) -> bool {
        aoww_sim_naval_air::aircraft_service::operations::aircraft_origins_valid(w, &CORE_NAVAL_AIR_HOST)
    }

    pub fn aircraft_model_choices(w: &World, owner: CountryId, wing: u32) -> Vec<(u32, String, u32)> {
        aoww_sim_naval_air::aircraft_service::operations::aircraft_model_choices(w, &CORE_NAVAL_AIR_HOST, owner, wing)
    }

    pub(crate) fn change_named_aircraft_stock(
        w: &mut World,
        owner: CountryId,
        id: u32,
        kind: EquipmentType,
        amount: i64,
    ) -> Result<(), String> {
        aoww_sim_naval_air::aircraft_service::operations::change_named_aircraft_stock(w, &CORE_NAVAL_AIR_HOST, owner, id, kind, amount)
    }
}

pub(crate) mod transfers {
    use crate::aircraft_service_runtime::{AircraftServiceLedger, ServiceModelSource, ServiceRole};
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CommandError, CountryId, EquipmentType, World};
    use aoww_sim_naval_air::aircraft_service::transfers::AssignAircraftError;

    fn map_err(e: AssignAircraftError) -> CommandError {
        match e {
            AssignAircraftError::Conflict(m) => CommandError::Conflict(m),
            AssignAircraftError::Forbidden(m) => CommandError::Forbidden(m),
            AssignAircraftError::ForbiddenOwned(m) => CommandError::forbidden(m),
            AssignAircraftError::NotFound(m) => CommandError::not_found(m),
            AssignAircraftError::Invalid(m) => CommandError::Invalid(m),
        }
    }

    pub(crate) fn assign_aircraft_models(
        w: &mut World,
        owner: CountryId,
        wing: u32,
        batches: &[(Option<u32>, u32)],
    ) -> Result<(), CommandError> {
        aoww_sim_naval_air::aircraft_service::transfers::assign_aircraft_models(w, &CORE_NAVAL_AIR_HOST, owner, wing, batches)
            .map_err(map_err)
    }

    pub(in crate::sim) fn prepare_aircraft_role(
        w: &World,
        ledger: &mut AircraftServiceLedger,
        c: u16,
        r: ServiceRole,
        src: &impl ServiceModelSource,
    ) -> Result<(), String> {
        aoww_sim_naval_air::aircraft_service::transfers::prepare_aircraft_role(w, ledger, c, r, src)
    }

    pub(in crate::sim) fn receive_service_production_batch(
        w: &mut World,
        deliveries: &[(u16, EquipmentType, u32, u32)],
    ) -> Result<(), String> {
        aoww_sim_naval_air::aircraft_service::transfers::receive_service_production_batch(w, &CORE_NAVAL_AIR_HOST, deliveries)
    }

    pub(in crate::sim) fn receive_service_production_batch_with_properties(
        w: &mut World,
        deliveries: &[(u16, EquipmentType, u32, u32, i32)],
    ) -> Result<(), String> {
        aoww_sim_naval_air::aircraft_service::transfers::receive_service_production_batch_with_properties(
            w,
            &CORE_NAVAL_AIR_HOST,
            deliveries,
        )
    }

    pub(in crate::sim) fn synchronize_aircraft_service(w: &mut World) -> Result<(), String> {
        aoww_sim_naval_air::aircraft_service::transfers::synchronize_aircraft_service(w, &CORE_NAVAL_AIR_HOST)
    }

    pub(in crate::sim) fn synchronize_aircraft_service_reporting(w: &mut World) -> Result<bool, String> {
        aoww_sim_naval_air::aircraft_service::transfers::synchronize_aircraft_service_reporting(w, &CORE_NAVAL_AIR_HOST)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::sim) fn aircraft_service_synchronized(w: &World) -> bool {
        aoww_sim_naval_air::aircraft_service::transfers::aircraft_service_synchronized(w, &CORE_NAVAL_AIR_HOST)
    }

    pub(in crate::sim) fn move_service_wings_to(w: &mut World, wings: &[u32], to: u16) -> [i64; 5] {
        aoww_sim_naval_air::aircraft_service::transfers::move_service_wings_to(w, wings, to)
    }

    pub(crate) fn state_aircraft_service(world: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::aircraft_service::transfers::state_aircraft_service(world, &CORE_NAVAL_AIR_HOST, b);
    }
}
