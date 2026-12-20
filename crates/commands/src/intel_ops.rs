use super::{AirMission, ArmyAbilityScope, CipherAction, CountryId, raids};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum IntelligenceCommand {
    OperativeEventChoice {
        owner: CountryId,
        dispatch_id: u64,
        option: u16,
    },
    CreateAgency {
        owner: CountryId,
    },
    /// Cancel an agency while it is still being created, releasing its factories.
    CancelAgencyCreation {
        owner: CountryId,
    },
    /// Stop an unfinished agency upgrade and release its factory reservation.
    CancelAgencyUpgrade {
        owner: CountryId,
    },
    Cipher {
        owner: CountryId,
        target: u16,
        action: CipherAction,
    },
    /// Give the agency an upgrade level (by index into `IntelData::upgrades`).
    UpgradeAgency {
        owner: CountryId,
        upgrade: usize,
    },
    /// Recruit an operative into a slot.
    RecruitOperative {
        owner: CountryId,
        slot: u8,
    },
    /// Recruit a named candidate from the country's recruitment pool (its id in
    /// `World::recruitment`); it takes the lowest free slot.
    RecruitCandidate {
        owner: CountryId,
        candidate: u64,
    },
    /// Remove a non-captured operative, retaining its named identity as an archive.
    RetireOperative {
        owner: CountryId,
        slot: u8,
    },
    /// Assign idle operatives to build a network against a country.
    AssignOperatives {
        owner: CountryId,
        target: u16,
        operatives: Vec<u8>,
    },
    AssignOperativesAt {
        owner: CountryId,
        target: u16,
        state: u16,
        operatives: Vec<u8>,
    },
    /// Start preparing an operation against a country.
    PrepareCoordinatedStrike {
        owner: CountryId,
        operation: usize,
        target: u16,
        operatives: Vec<u8>,
        strategic_region: u16,
        wing: u32,
        mission: AirMission,
    },
    PrepareOperation {
        owner: CountryId,
        operation: usize,
        target: u16,
        operatives: Vec<u8>,
    },
    /// Cancel an operation in preparation; its operatives go back to idle.
    CancelOperation {
        owner: CountryId,
        operation: usize,
        target: u16,
    },
    /// Recall operatives assigned to an intelligence network against `target`.
    RecallOperatives {
        owner: CountryId,
        target: u16,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum OperationsCommand {
    AddMissileLendLease {
        owner: CountryId,
        target: u16,
        model: u32,
        amount: u32,
        monthly: bool,
        percent: bool,
        daily: bool,
    },
    /// Special projects: start `project` in facility `facility` (its province identity,
    /// paying its breakthrough cost), cancel the facility's project, put a scientist (index in
    /// `World::sp_scientists`) in it or take it out, or recruit a scientist of a specialization
    /// for `RECRUIT_SCIENTIST_COST` political power.
    /// Facility identity is its province, so removals cannot retarget a queued command.
    StartSpecialProject {
        owner: CountryId,
        facility: u32,
        project: u16,
    },
    CancelSpecialProject {
        owner: CountryId,
        facility: u32,
    },
    AssignScientist {
        owner: CountryId,
        facility: u32,
        scientist: Option<u32>,
    },
    RecruitScientist {
        owner: CountryId,
        specialization: u8,
    },
    SupportScientist {
        owner: CountryId,
        scientist: u32,
        facility: Option<u32>,
    },
    CreateRaid {
        owner: CountryId,
        raid_type: u16,
        target: u32,
        source: u32,
        unit: raids::RaidUnit,
        risk: u8,
    },
    CreateShipRaid {
        owner: CountryId,
        raid_type: u16,
        target: u32,
        ship: u64,
        unit: raids::RaidUnit,
        risk: u8,
    },
    CreateMissileLauncher {
        owner: CountryId,
        state: Option<u32>,
        ship: Option<u64>,
        slot: u32,
    },
    LoadMissileLauncher {
        owner: CountryId,
        launcher: u32,
        design: u32,
        amount: u32,
    },
    UnloadMissileLauncher {
        owner: CountryId,
        launcher: u32,
        amount: u32,
    },
    LaunchMissiles {
        owner: CountryId,
        launcher: u32,
        target: u32,
        amount: u32,
    },
    StartMissileProduction {
        owner: CountryId,
        equipment: String,
        factories: u32,
    },
    CreateCapturedLeaderRaid {
        owner: CountryId,
        raid_type: u16,
        leader: u32,
        capture_id: u64,
        source: u32,
        unit: raids::RaidUnit,
        risk: u8,
    },
    SetCarrierOffensiveStance {
        owner: CountryId,
        ship: u64,
        stance: u8,
    },
    LaunchRaid {
        owner: CountryId,
        id: u32,
    },
    CancelRaid {
        owner: CountryId,
        id: u32,
    },
    SetMilitarySpirit {
        owner: CountryId,
        idea: String,
    },
    CancelAirborneFlight {
        owner: CountryId,
        flight: u64,
    },
    /// Begin creating the country's intelligence agency.
    SetSpymaster {
        owner: CountryId,
        country: u16,
    },
    SetAgencyEmblem {
        owner: CountryId,
        picture: String,
    },
    SetPlanSharing {
        owner: CountryId,
        enabled: bool,
    },
    SetAlliedPlansVisible {
        owner: CountryId,
        enabled: bool,
    },
    ActivateArmyAbility {
        owner: CountryId,
        scope: ArmyAbilityScope,
        ability: String,
    },
    /// Close an open toggle ability (docs/land.md#toggle-abilities).
    CancelArmyAbility {
        owner: CountryId,
        scope: ArmyAbilityScope,
        ability: String,
    },
    DeployArmyHq {
        owner: CountryId,
        scope: ArmyAbilityScope,
        template: u8,
        province: u32,
    },
    RedeployArmyHq {
        owner: CountryId,
        scope: ArmyAbilityScope,
        division: u32,
    },
    SendVolunteers {
        owner: CountryId,
        target: u16,
        divisions: Vec<u32>,
    },
    RecallVolunteers {
        owner: CountryId,
        target: u16,
    },
    /// Lend an air wing to a country at war (docs/air.md#air-volunteers).
    SendAirVolunteers {
        owner: CountryId,
        target: u16,
        wing: u32,
    },
    /// Take a lent air wing back.
    RecallAirVolunteers {
        owner: CountryId,
        wing: u32,
    },
    SetIntelNetworkQuiet {
        owner: CountryId,
        target: u16,
        quiet: bool,
    },
    SetSamDefencePolicy {
        owner: CountryId,
        mapping: u8,
        targets: Vec<u8>,
    },
    SetSamDefenceLauncher {
        owner: CountryId,
        launcher: u32,
        enabled: bool,
    },
    SetEnergyPriorities {
        owner: CountryId,
        priorities: Option<[u8; 3]>,
    },
    SetFactionDoctrineSharing {
        owner: CountryId,
        folder: String,
        enabled: bool,
    },
    SetFactionTheater {
        owner: CountryId,
        theater: u32,
        commander: u32,
        members: Vec<u16>,
        regions: Vec<u16>,
    },
    RemoveFactionTheater {
        owner: CountryId,
        theater: u32,
    },
    SetArmyHqRoot {
        owner: CountryId,
        scope: ArmyAbilityScope,
        root: u32,
    },
    WithdrawArmyHq {
        owner: CountryId,
        scope: ArmyAbilityScope,
    },
    SetArmyHqProximity {
        owner: CountryId,
        scope: ArmyAbilityScope,
        proximity: u8,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum OperativeMissionCommand {
    AssignOperativeMission { owner: CountryId, slot: u8, mission: u8, target: u16, state: Option<u16> },
    RecallOperativeMission { owner: CountryId, slot: u8 },
}
