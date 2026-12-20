use super::{AirMission, AirWingType, CountryId, LendLeaseLine, LicenseSource, NavalMission, SeaRefuelQuote};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum DiplomacyCommand {
    /// Start justifying a war goal against `target`.
    Justify {
        owner: CountryId,
        target: u16,
    },
    /// Stop the war goal justification under way.
    CancelJustify {
        owner: CountryId,
    },
    /// Declare war on `target` with a war goal against it.
    DeclareWar {
        owner: CountryId,
        target: u16,
    },
    /// Guarantee a country's independence, or withdraw the guarantee.
    SetGuarantee {
        owner: CountryId,
        target: u16,
        enabled: bool,
    },
    /// Break the non-aggression pact with `target`, when the rules allow it (`can_break_non_aggression`).
    BreakNonAggression {
        owner: CountryId,
        target: u16,
    },
    /// Leave the current faction, transferring leadership if necessary.
    LeaveFaction {
        owner: CountryId,
    },
    KickFaction {
        owner: CountryId,
        target: u16,
    },
    /// Ask a faction member or subject to join an existing war.
    CallAlly {
        owner: CountryId,
        ally: CountryId,
        enemy: CountryId,
    },
    SendDiplomaticRequest {
        owner: CountryId,
        target: u16,
        kind: aoww_diplomacy::requests::RequestKind,
    },
    RespondDiplomaticRequest {
        owner: CountryId,
        from: u16,
        kind: aoww_diplomacy::requests::RequestKind,
        accept: bool,
    },
    /// Give `target` back the states `owner` holds that are `target`'s cores,
    /// reviving it if it is gone; `puppet` makes it `owner`'s subject.
    ReleaseCountry {
        owner: CountryId,
        target: u16,
        puppet: bool,
    },
    /// Move one of this country's subjects by one autonomous-state tier.
    ChangeSubjectAutonomy {
        owner: CountryId,
        subject: CountryId,
        increase: bool,
    },
    /// Reinstate a government in exile this country hosts (see `World::check_reinstate_exile`).
    ReinstateExile {
        owner: CountryId,
        exile: CountryId,
    },
    /// Send a government in exile this country hosts what it lacks to raise and refit its
    /// divisions (see `World::check_equip_exile`).
    EquipExile {
        owner: CountryId,
        exile: CountryId,
    },
    /// Bring this country's military attaché home from `target`.
    RecallAttache {
        owner: CountryId,
        target: u16,
    },
    /// Start a lend-lease to `target`, or replace the lines of the one running
    /// (see `World::can_lend_lease`).
    LendLease {
        owner: CountryId,
        target: u16,
        lines: Vec<LendLeaseLine>,
    },
    /// Stop this country's lend-lease to `target`.
    CancelLendLease {
        owner: CountryId,
        target: u16,
    },
    RequestLicenseAccess {
        owner: CountryId,
        seller: CountryId,
    },
    ReplyLicenseAccess {
        owner: CountryId,
        request: u64,
        accept: bool,
    },
    RevokeLicenseAccess {
        owner: CountryId,
        buyer: u16,
    },
    RequestProductionLicense {
        owner: CountryId,
        seller: CountryId,
        source: LicenseSource,
        cost_factor: f64,
    },
    ReplyProductionLicense {
        owner: CountryId,
        request: u64,
        accept: bool,
    },
    CancelNamedProductionLicense {
        owner: CountryId,
        license: u64,
    },
    CancelProductionLicense {
        owner: CountryId,
        licensor: u16,
        licensee: u16,
        equipment: String,
    },
    /// Embargo `target` (costs `NDiplomacy.EMBARGO_COST` political power) or lift the embargo.
    Embargo {
        owner: CountryId,
        target: u16,
        on: bool,
    },
    /// Start (costs `NDiplomacy.BASE_IMPROVE_RELATION_COST` political power, then a daily upkeep)
    /// or stop improving `target`'s opinion of the owner.
    ImproveRelations {
        owner: CountryId,
        target: u16,
        on: bool,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum AirNavyCommand {
    CreateNavalDesign {
        owner: CountryId,
        hull: String,
        name: String,
        source: Option<String>,
        modules: std::collections::BTreeMap<String, String>,
        upgrades: std::collections::BTreeMap<String, u32>,
        mio: Option<u32>,
    },
    SetNavalDesignObsolete {
        owner: CountryId,
        design: u32,
        obsolete: bool,
    },
    SetNavalPortRepairPolicy {
        owner: CountryId,
        port: u32,
        priority: u8,
        enabled: bool,
    },
    SetFleetRepairPolicy {
        owner: CountryId,
        fleet_id: u32,
        priority: u8,
        split: bool,
    },
    SetFleetAggression {
        owner: CountryId,
        fleet_id: u32,
        level: u8,
    },
    CreateParentFleet {
        owner: CountryId,
        name: String,
        taskforces: Vec<u32>,
    },
    RenameParentFleet {
        owner: CountryId,
        parent: u32,
        name: String,
    },
    ReassignParentFleetTaskforces {
        owner: CountryId,
        parent: u32,
        taskforces: Vec<u32>,
    },
    SetParentFleetAdmiral {
        owner: CountryId,
        parent: u32,
        admiral: Option<u32>,
    },
    RemoveParentFleet {
        owner: CountryId,
        parent: u32,
    },
    ScuttleNavalRefit {
        owner: CountryId,
        id: u64,
    },
    /// Deploy a new air wing at a state air base.
    DeployAirWing {
        owner: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    },
    DeployAircraftModels {
        owner: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        batches: Vec<(Option<u32>, u32)>,
        name: Option<String>,
    },
    SplitAirWing {
        owner: CountryId,
        wing_id: u32,
        batches: Vec<(Option<u32>, u32)>,
        name: Option<String>,
    },
    AssignAircraftModels {
        owner: CountryId,
        wing_id: u32,
        batches: Vec<(Option<u32>, u32)>,
    },
    SetAirReinforcement {
        owner: CountryId,
        wing_id: u32,
        rule: u8,
    },
    /// Set air wing mission and target air zone.
    SetAirMission {
        owner: CountryId,
        wing_id: u32,
        mission: AirMission,
        target_zone: Option<u16>,
    },
    /// Rebase an air wing to another state air base.
    RebaseAirWing {
        owner: CountryId,
        wing_id: u32,
        new_base_state: u16,
    },
    EmbarkAirWing {
        owner: CountryId,
        wing_id: u32,
        ship: u64,
    },
    /// Disband an air wing and return planes to reserves.
    DisbandAirWing {
        owner: CountryId,
        wing_id: u32,
    },
    CreateNamedFleet {
        owner: CountryId,
        base_prov: u32,
        ships: Vec<u64>,
    },
    TransferNamedShips {
        owner: CountryId,
        ships: Vec<u64>,
        target: Option<u32>,
    },
    BuildNamedShip {
        owner: CountryId,
        hull: String,
        variant: Option<String>,
        name: String,
        port: u32,
        dockyards: u32,
    },
    RefitNamedShip {
        owner: CountryId,
        ship: u64,
        hull: String,
        variant: Option<String>,
        dockyards: u32,
    },
    SetNavalWorkPaused {
        owner: CountryId,
        id: u64,
        paused: bool,
    },
    CancelNavalWork {
        owner: CountryId,
        id: u64,
    },
    SetNavalRepairLimit {
        owner: CountryId,
        limit: u32,
    },
    SetNamedRepairPaused {
        owner: CountryId,
        ship: u64,
        paused: bool,
    },
    /// Create a new naval fleet / task force at a coastal port.
    CreateFleet {
        owner: CountryId,
        base_prov: u32,
        capitals: u32,
        screens: u32,
        submarines: u32,
    },
    /// Set a fleet's naval mission and target strategic sea zone.
    SetFleetMission {
        owner: CountryId,
        fleet_id: u32,
        mission: NavalMission,
        target_zone: Option<u16>,
    },
    /// Ordinary Hold returns to the nearest usable port; Ctrl-Hold stays put.
    SetFleetHold {
        owner: CountryId,
        fleet_id: u32,
        stay: bool,
    },
    /// Rebase a fleet to another friendly coastal port.
    RebaseFleet {
        owner: CountryId,
        fleet_id: u32,
        new_base_prov: u32,
    },
    /// Disband a fleet, returning ships to reserve.
    DisbandFleet {
        owner: CountryId,
        fleet_id: u32,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ExileAirCommand {
    /// Form a host-owned wing using a hosted government's veteran manpower.
    DeployExileAirWing { owner: CountryId, exile: CountryId, base_state: u16, wing_type: AirWingType, count: u32 },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum SeaRefuelCommand {
    /// Dispatch physical anonymous convoy fuel cargo to an owned named task force.
    LaunchSeaRefuel { owner: CountryId, fleet: u32, source_port: u32, fuel: u64, expected: Option<SeaRefuelQuote> },
    /// Return the actual transport; no remote fuel or convoy refund.
    CancelSeaRefuel { owner: CountryId, id: u64 },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum NavalInvasionCommand {
    /// Plan a naval invasion of a coastal province with these divisions (C4c).
    CreateNavalInvasion {
        owner: CountryId,
        target: u32,
        divisions: Vec<u32>,
    },
    /// Launch a prepared naval invasion: its divisions sail and land.
    ExecuteNavalInvasion {
        owner: CountryId,
        plan: u32,
    },
    CancelNavalInvasion {
        owner: CountryId,
        plan: u32,
    },
}
