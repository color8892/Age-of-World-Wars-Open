#[cfg(any(test, feature = "test-support"))]
#[path = "../air/air_combat_loss_witness.rs"]
pub(crate) mod air_combat_loss_witness;

pub mod air_wing_names {
    use crate::sim::{Bin, World};

    pub fn air_wing_name(w: &World, wing: u32) -> Option<&str> {
        aoww_sim_naval_air::air_wing_names::air_wing_name(w, wing)
    }

    pub fn reconcile_air_wing_names(w: &mut World) {
        aoww_sim_naval_air::air_wing_names::reconcile_air_wing_names(w);
    }

    pub(crate) fn set_air_wing_name(w: &mut World, wing: u32, name: &str) -> Result<(), String> {
        aoww_sim_naval_air::air_wing_names::set_air_wing_name(w, wing, name)
    }

    pub(crate) fn state_air_wing_names(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_wing_names::state_air_wing_names(w, b);
    }
}

pub(crate) mod air_war_score {
    use crate::sim::World;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    pub(crate) fn record_air_kill_score(world: &mut World, victim: u16, ic: f64, shooters: &[(u16, f64)]) {
        aoww_sim_naval_air::air_war_score::record_air_kill_score(world, &CORE_NAVAL_AIR_HOST, victim, ic, shooters);
    }

    #[cfg(feature = "test-support")]
    pub fn record_bombing_score(w: &mut World, actor: u16, enemy: u16, hp: f64) {
        aoww_sim_naval_air::air_war_score::record_bombing_score(w, &CORE_NAVAL_AIR_HOST, actor, enemy, hp);
    }

    #[cfg(feature = "test-support")]
    pub fn record_sunk_convoy_score(w: &mut World, actor: u16, enemy: u16, convoys: i32) {
        aoww_sim_naval_air::air_war_score::record_sunk_convoy_score(w, &CORE_NAVAL_AIR_HOST, actor, enemy, convoys);
    }

    pub(crate) fn decay_bombing_war_score(w: &mut World) {
        aoww_sim_naval_air::air_war_score::decay_bombing_war_score(w, &CORE_NAVAL_AIR_HOST);
    }
}

pub(crate) mod aces {
    use crate::sim::{Bin, CountryId, World};

    pub use aoww_sim_naval_air::aces::{Ace, AceBonus};

    pub(crate) fn add_ace(w: &mut World, owner: CountryId, name: &str, surname: &str, callsign: &str, kind: &str) -> bool {
        aoww_sim_naval_air::aces::add_ace(w, owner, name, surname, callsign, kind)
    }

    pub(crate) fn tick_aces(world: &mut World) {
        aoww_sim_naval_air::aces::tick_aces(world);
    }

    pub(crate) fn state_aces(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::aces::state_aces(w, b);
    }
}

pub(crate) mod air_wing_reorg_progress {}

pub mod air_wing_sizes {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirWing, CommandError, World};
    use crate::units_data::{AirWingBase, AirWingUnitSpec};

    pub fn native_aircraft_unit_spec(w: &World, model: u32, base: AirWingBase) -> Result<Option<AirWingUnitSpec>, String> {
        aoww_sim_naval_air::air_wing_sizes::native_aircraft_unit_spec(w, &CORE_NAVAL_AIR_HOST, model, base)
    }

    pub fn air_wing_native_spec(w: &World, wing: &AirWing) -> Result<Option<AirWingUnitSpec>, String> {
        aoww_sim_naval_air::air_wing_sizes::air_wing_native_spec(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub fn air_deploy_count_check(w: &World, count: u32) -> Result<(), CommandError> {
        aoww_sim_naval_air::air_wing_sizes::air_deploy_count_check(w, count).map_err(CommandError::invalid)
    }

    pub(crate) fn native_aircraft_wing_size(w: &World, model: u32, base: AirWingBase) -> Result<Option<u32>, String> {
        aoww_sim_naval_air::air_wing_sizes::native_aircraft_wing_size(w, &CORE_NAVAL_AIR_HOST, model, base)
    }

    pub(crate) fn aircraft_wing_base(w: &World, ship: Option<u64>) -> Result<AirWingBase, String> {
        aoww_sim_naval_air::air_wing_sizes::aircraft_wing_base(w, &CORE_NAVAL_AIR_HOST, ship)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn air_wing_capacity(w: &World, wing: &AirWing) -> Result<u32, String> {
        aoww_sim_naval_air::air_wing_sizes::air_wing_capacity(w, &CORE_NAVAL_AIR_HOST, wing)
    }
}

pub mod air_reinforcement {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};

    pub use aoww_sim_naval_air::air_reinforcement::AIR_REINFORCEMENT_RULES;

    use aoww_sim_naval_air::air_reinforcement::AirReinforcementError;

    pub fn air_reinforcement_rule(w: &World, wing: u32) -> u8 {
        aoww_sim_naval_air::air_reinforcement::air_reinforcement_rule(w, wing)
    }

    pub fn air_reinforcement_rule_name(w: &World, wing: u32) -> &'static str {
        aoww_sim_naval_air::air_reinforcement::air_reinforcement_rule_name(w, wing)
    }

    pub fn set_air_reinforcement(w: &mut World, owner: CountryId, wing: u32, rule: u8) -> Result<(), CommandError> {
        aoww_sim_naval_air::air_reinforcement::set_air_reinforcement(w, &CORE_NAVAL_AIR_HOST, owner, wing, rule).map_err(|e| match e {
            AirReinforcementError::Invalid(m) => CommandError::Invalid(m),
            AirReinforcementError::NotFound(m) => CommandError::not_found(m),
            AirReinforcementError::Forbidden(m) => CommandError::Forbidden(m),
        })
    }

    pub(crate) fn state_air_reinforcement(world: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_reinforcement::state_air_reinforcement(world, &CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod air_volunteers {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, CommandError, CountryId, World};
    pub use aoww_sim_naval_air::air_volunteers::AirVolunteer;

    pub fn air_volunteer_rows(w: &World, sender: CountryId) -> Vec<AirVolunteer> {
        aoww_sim_naval_air::air_volunteers::air_volunteer_rows(w, sender)
    }

    pub fn can_send_air_volunteers(w: &World, sender: CountryId, receiver: CountryId, wing: u32) -> Result<usize, CommandError> {
        aoww_sim_naval_air::air_volunteers::can_send_air_volunteers(w, sender, receiver, wing).map_err(CommandError::from)
    }

    pub use aoww_sim_naval_air::air_volunteers::air_volunteer_candidate;

    pub(crate) fn is_air_volunteer_wing(w: &World, wing: u32) -> bool {
        aoww_sim_naval_air::air_volunteers::is_air_volunteer_wing(w, wing)
    }

    pub(crate) fn send_air_volunteers(w: &mut World, sender: CountryId, receiver: CountryId, wing: u32) -> Result<(), CommandError> {
        aoww_sim_naval_air::air_volunteers::send_air_volunteers(w, &CORE_NAVAL_AIR_HOST, sender, receiver, wing).map_err(CommandError::from)
    }

    pub(crate) fn recall_air_volunteers(world: &mut World, sender: CountryId, wing: u32) -> Result<(), CommandError> {
        aoww_sim_naval_air::air_volunteers::recall_air_volunteers(world, &CORE_NAVAL_AIR_HOST, sender, wing).map_err(CommandError::from)
    }

    pub(crate) fn tick_air_volunteers(world: &mut World) {
        aoww_sim_naval_air::air_volunteers::tick_air_volunteers(world, &CORE_NAVAL_AIR_HOST);
    }

    pub(crate) fn state_air_volunteers(world: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_volunteers::state_air_volunteers(world, b);
    }
}

pub(crate) mod air_combat {
    #[cfg(feature = "test-support")]
    use crate::defines::Defines;
    #[cfg(feature = "test-support")]
    use std::collections::BTreeMap;

    pub(crate) use aoww_sim_naval_air::air_combat::GroupRole;

    #[cfg(feature = "test-support")]
    pub(crate) use aoww_sim_naval_air::air_combat::{GroupLosses, SideGroups};

    #[cfg(feature = "test-support")]
    pub fn rules(d: &Defines) -> aoww_air_combat::Rules {
        aoww_sim_naval_air::air_combat::rules(d)
    }

    #[cfg(feature = "test-support")]
    pub fn mission_disruption(
        sides: &[SideGroups],
        d: &Defines,
        carrier: bool,
        at_war: impl Fn(u16, u16) -> bool,
        allied: impl Fn(u16, u16) -> bool,
        detection: impl Fn(u16) -> f64,
    ) -> BTreeMap<(u16, usize), f64> {
        aoww_sim_naval_air::air_combat::mission_disruption(sides, d, carrier, at_war, allied, detection)
    }

    #[cfg(feature = "test-support")]
    pub fn settle_groups_one_with_completion(
        zone: u16,
        hour: u64,
        sides: &[SideGroups],
        at_war: impl Fn(u16, u16) -> bool,
        d: &Defines,
        detected: impl Fn(u16) -> f64,
        completion: &BTreeMap<(u16, usize), f64>,
        reach: impl Fn(u16, u16) -> f64,
    ) -> Vec<GroupLosses> {
        aoww_sim_naval_air::air_combat::settle_groups_one_with_completion(zone, hour, sides, at_war, d, detected, completion, reach)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) use super::air_combat_loss_witness as loss_witness;
}

pub(crate) mod air_transport {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirMission, Bin, CountryId, World};

    pub(crate) fn air_supply_activation_cost(world: &World, owner: CountryId, wing: u32, mission: AirMission) -> i32 {
        aoww_sim_naval_air::air_transport::air_supply_activation_cost(world, owner, wing, mission)
    }

    pub(crate) fn ensure_airborne_battle_front(w: &mut World) {
        aoww_sim_naval_air::air_transport::ensure_airborne_battle_front(w);
    }

    pub(crate) fn reapply_air_supply_drops(w: &mut World, hour: u32) {
        aoww_sim_naval_air::air_transport::reapply_ground_supply_drops(w, &CORE_NAVAL_AIR_HOST, hour);
    }

    pub(crate) fn deliver_persistent_air_supply(w: &mut World) {
        aoww_sim_naval_air::air_transport::deliver_persistent_air_supply(w, &CORE_NAVAL_AIR_HOST);
    }

    pub(crate) fn state_air_transport(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_transport::state_air_transport(w, b);
    }
}

pub mod air_recon {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{Bin, World};

    pub fn air_recon_intel_levels(w: &World, observer: u16, target: u16) -> [f64; 4] {
        aoww_sim_naval_air::air_recon::air_recon_intel_levels(w, observer, target)
    }

    pub fn air_recon_visible(w: &World, observer: u16, province: u32) -> bool {
        aoww_sim_naval_air::air_recon::air_recon_visible(w, observer, province)
    }

    pub(crate) fn state_scouts(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_recon::state_scouts(w, b);
    }

    pub(crate) fn state_air_recon(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_recon::state_air_recon(w, &CORE_NAVAL_AIR_HOST, b);
    }
}

pub mod air_defense {
    use crate::country_ai::BuildingKind;
    #[cfg(feature = "test-support")]
    use crate::sim::air_operations::AirMissionAssessment;
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    use crate::sim::{Bin, CountryId, World};
    pub use aoww_sim_naval_air::air_defense::{AirDetection, radar_range};

    pub fn radar_coverage(w: &World, owner: CountryId, zone: u16) -> f64 {
        aoww_sim_naval_air::air_defense::radar_coverage(w, &CORE_NAVAL_AIR_HOST, owner, zone)
    }

    pub fn air_detection(w: &World, owner: CountryId, zone: u16) -> AirDetection {
        aoww_sim_naval_air::air_defense::air_detection(w, &CORE_NAVAL_AIR_HOST, owner, zone)
    }

    pub fn state_bombing_damage_multiplier(w: &World, s: usize) -> f64 {
        aoww_sim_naval_air::air_defense::state_bombing_damage_multiplier(w, s)
    }

    pub(crate) fn queueable_air_defense_level(w: &World, c: u16, s: usize, kind: BuildingKind) -> i32 {
        aoww_sim_naval_air::air_defense::queueable_air_defense_level(w, &CORE_NAVAL_AIR_HOST, CountryId(c), s, kind)
    }

    pub(crate) fn radar_state_center(w: &World, s: usize) -> Option<(f64, f64)> {
        aoww_sim_naval_air::air_defense::radar_state_center(w, &CORE_NAVAL_AIR_HOST, s)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn air_detection_with_assessments(
        w: &World,
        owner: CountryId,
        zone: u16,
        hour: u64,
        assessments: &[AirMissionAssessment],
    ) -> AirDetection {
        let mapped: Vec<(bool, u32)> = assessments.iter().map(|a| (a.blocked.is_some(), a.sorties)).collect();
        aoww_sim_naval_air::air_defense::air_detection_with_assessments(w, &CORE_NAVAL_AIR_HOST, owner, zone, hour, &mapped)
    }

    pub(crate) fn state_air_defense(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::air_defense::state_air_defense(w, b);
    }
}

pub mod air_wing_reorganization {
    use crate::sim::CommandError;

    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirWingType, CountryId, World};

    pub(crate) fn deploy_aircraft_batches(
        w: &mut World,
        owner: CountryId,
        base_state: u16,
        kind: AirWingType,
        batches: &[(Option<u32>, u32)],
        name: Option<&str>,
    ) -> Result<u32, CommandError> {
        aoww_sim_naval_air::air_wing_reorganization::deploy_aircraft_batches(
            w,
            &CORE_NAVAL_AIR_HOST,
            owner,
            base_state,
            kind,
            batches,
            name,
        )
        .map_err(CommandError::from)
    }

    pub(crate) fn split_air_wing_batches(
        world: &mut World,
        owner: CountryId,
        source: u32,
        batches: &[(Option<u32>, u32)],
        name: Option<&str>,
    ) -> Result<u32, CommandError> {
        aoww_sim_naval_air::air_wing_reorganization::split_air_wing_batches(world, &CORE_NAVAL_AIR_HOST, owner, source, batches, name)
            .map_err(CommandError::from)
    }
}

pub mod airport_fuel {
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;

    use crate::sim::{AirWing, Bin, CountryId, World};
    pub(crate) use aoww_logistics::fuel::{debit_national, national_available};

    pub fn air_fuel_budget_key(w: &World, wing: &AirWing) -> (u16, Option<u32>) {
        aoww_sim_naval_air::airport_fuel::air_fuel_budget_key(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub fn airport_fuel_base_valid(w: &World, owner: CountryId, province: u32) -> bool {
        aoww_sim_naval_air::airport_fuel::airport_fuel_base_valid(w, &CORE_NAVAL_AIR_HOST, owner, province)
    }

    pub fn airport_planned_fuel_micro(w: &World, wing: &AirWing) -> u64 {
        aoww_sim_naval_air::airport_fuel::airport_planned_fuel_micro(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub fn airport_fuel_reach(w: &World) -> Vec<bool> {
        aoww_sim_naval_air::airport_fuel::airport_fuel_reach(w, &CORE_NAVAL_AIR_HOST)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn air_fuel_available_micro(w: &World, wing: &AirWing) -> u64 {
        aoww_sim_naval_air::airport_fuel::air_fuel_available_micro(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub(crate) fn consume_air_fuel_micro(w: &mut World, wing: &AirWing, wanted: u64) -> u64 {
        aoww_sim_naval_air::airport_fuel::consume_air_fuel_micro(w, &CORE_NAVAL_AIR_HOST, wing, wanted)
    }

    pub(crate) fn reconcile_airport_fuel_buffers(w: &mut World) {
        aoww_sim_naval_air::airport_fuel::reconcile_airport_fuel_buffers(w, &CORE_NAVAL_AIR_HOST);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn prepare_airport_fuel_buffers(w: &mut World, hour: u64) {
        aoww_sim_naval_air::airport_fuel::prepare_airport_fuel_buffers(w, &CORE_NAVAL_AIR_HOST, hour);
    }

    pub(crate) fn state_airport_fuel(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::airport_fuel::state_airport_fuel(w, &CORE_NAVAL_AIR_HOST, b);
    }
}
