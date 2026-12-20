use super::*;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Recruit {
        template: u8,
        expected_template_id: u32,
        count: u16,
        subject: Option<String>,
    },
    TrainingPriority {
        index: u16,
        count: u16,
        expected_day: u32,
        expected_template_id: u32,
        priority: u8,
    },
    TrainingLocation {
        index: u16,
        count: u16,
        expected_day: u32,
        expected_template_id: u32,
        state: u32,
    },
    TrainingResize {
        index: u16,
        count: u16,
        expected_day: u32,
        expected_template_id: u32,
        increase: bool,
    },
    TrainingCancel {
        index: u16,
        expected_day: u32,
        expected_template_id: u32,
    },
    TemplateCreate {
        draft: TemplateDraft,
    },
    TemplateCopy {
        index: u8,
        expected_template_id: u32,
        name: String,
    },
    TemplateUpdate {
        index: u8,
        expected_template_id: u32,
        draft: TemplateDraft,
    },
    TemplateDelete {
        index: u8,
        expected_template_id: u32,
    },
    TemplateEquipment {
        index: u8,
        expected_template_id: u32,
        equipment: String,
        order: Vec<u32>,
        blocked: Vec<u32>,
        automatic: bool,
        strict: bool,
    },
    /// One preferred design for a template's equipment slot (0 clears it).
    TemplateEquipmentDesign {
        index: u8,
        expected_template_id: u32,
        equipment: String,
        design: u32,
        automatic: bool,
        strict: bool,
    },
    TemplateGarrison {
        index: u8,
        expected_template_id: u32,
    },
    DivisionsConvert {
        divisions: Vec<u32>,
        template: u8,
        expected_template_id: u32,
    },
    AircraftDesign {
        airframe: Option<String>,
        name: String,
        modules: BTreeMap<String, String>,
        parent: Option<u32>,
        mio: Option<u32>,
    },
    NavalDesign {
        hull: String,
        name: String,
        source: Option<String>,
        modules: BTreeMap<String, String>,
        upgrades: BTreeMap<String, u32>,
        mio: Option<u32>,
    },
    NavalDesignObsolete {
        design: u32,
        obsolete: bool,
    },
    DoctrineUseBank {
        track: String,
        amount: f64,
    },
    ConstructionBuild {
        state: u32,
        province: Option<u32>,
        building: String,
        count: u16,
    },
    ConstructionCatalogCancel {
        index: u16,
    },
    ConstructionCatalogMove {
        index: u16,
        up: bool,
    },
    ConstructionRailway {
        start: u32,
        target: u32,
        levels: u8,
    },
    ConstructionRepairs,
    EnergyPriorities {
        mode: String,
        ranks: Option<[u8; 3]>,
    },
    StateRepairs {
        state: u32,
    },
    ConstructionCancel {
        index: u16,
    },
    ConstructionMove {
        index: u16,
        up: bool,
    },
    SupplyHubMotorization {
        province: u32,
        level: u8,
    },
    AgencyCreate,
    AgencyUpgrade {
        upgrade: String,
    },
    AgencyCancelCreation,
    AgencyCancelUpgrade,
    SpymasterSet {
        country: String,
    },
    AgencyEmblemSet {
        picture: String,
    },
    PlanSharingSet {
        enabled: bool,
    },
    AlliedPlansVisible {
        enabled: bool,
    },
    OperativeRecruit {
        slot: u8,
    },
    OperativeEventChoice {
        dispatch_id: u64,
        option: u16,
    },
    OperativeHire {
        candidate: u64,
    },
    OperativeRetire {
        slot: u8,
    },
    IntelCoordinatedStrikePrepare {
        operation: String,
        target: String,
        operatives: Vec<u8>,
        strategic_region: u16,
        wing: u32,
        mission: String,
    },
    IntelOperationPrepare {
        operation: String,
        target: String,
        operatives: Vec<u8>,
    },
    IntelOperationCancel {
        operation: String,
        target: String,
    },
    OperativeMissionAssign {
        slot: u8,
        mission: String,
        target: Option<String>,
        state: Option<u32>,
    },
    OperativeMissionRecall {
        slot: u8,
    },
    Cipher {
        target: String,
        action: String,
    },
    AdvisorSet {
        character: String,
        advisor: String,
        seat: u32,
    },
    TradeAdd {
        seller: String,
        resource: String,
    },
    TradeCancel {
        seller: String,
        resource: String,
    },
    TradeCancelResource {
        resource: String,
    },
    AirDeploy {
        state: u32,
        wing_type: String,
        count: u32,
    },
    AirDeployModels {
        state: u32,
        wing_type: String,
        batches: Vec<AircraftBatch>,
        name: Option<String>,
    },
    AirSplit {
        wing_id: u32,
        batches: Vec<AircraftBatch>,
        name: Option<String>,
    },
    ExileAirDeploy {
        exile: String,
        state: u32,
        wing_type: String,
        count: u32,
    },
    AirMission {
        wing_id: u32,
        mission: String,
        zone: Option<u16>,
    },
    AirRebase {
        wing_id: u32,
        state: u32,
    },
    AirDisband {
        wing_id: u32,
    },
    AirModels {
        wing_id: u32,
        batches: Vec<AircraftBatch>,
    },
    AirReinforcement {
        wing_id: u32,
        rule: String,
    },
    AirEmbark {
        wing_id: u32,
        ship: u64,
    },
    CarrierStance {
        ship: u64,
        stance: u8,
    },
    ParentFleetCreate {
        name: String,
        taskforces: Vec<u32>,
    },
    ParentFleetRename {
        parent: u32,
        name: String,
    },
    ParentFleetReassign {
        parent: u32,
        taskforces: Vec<u32>,
    },
    ParentFleetAdmiral {
        parent: u32,
        admiral: Option<u32>,
    },
    ParentFleetRemove {
        parent: u32,
    },
    FleetCreate {
        port: u32,
        ships: Vec<u64>,
    },
    FleetTransfer {
        ships: Vec<u64>,
        fleet_id: Option<u32>,
    },
    FleetRefuel {
        fleet_id: u32,
        source_port: u32,
        fuel: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<crate::sim::SeaRefuelQuote>,
    },
    FleetRefuelCancel {
        id: u64,
    },
    FleetMission {
        fleet_id: u32,
        mission: String,
        zone: Option<u16>,
    },
    FleetHold {
        fleet_id: u32,
        stay: bool,
    },
    FleetRebase {
        fleet_id: u32,
        port: u32,
    },
    FleetDisband {
        fleet_id: u32,
    },
    DiplomacyRequest {
        target: String,
        request: String,
    },
    DiplomacyRespond {
        from: String,
        request: String,
        accept: bool,
    },
    DiplomacyGuarantee {
        target: String,
        enabled: bool,
    },
    DiplomacyLeaveFaction,
    DiplomacyKickFaction {
        target: String,
    },
    DiplomacyCallAlly {
        ally: String,
        enemy: String,
    },
    LendLease {
        target: String,
        lines: Vec<LendLeaseOrder>,
    },
    LendLeaseCancel {
        target: String,
    },
    LicenseAccessRequest {
        seller: String,
    },
    LicenseAccessReply {
        request: u64,
        accept: bool,
    },
    LicenseAccessRevoke {
        buyer: String,
    },
    LicenseRequest {
        seller: String,
        source: LicenseSelection,
        cost_factor: Option<f64>,
    },
    LicenseReply {
        request: u64,
        accept: bool,
    },
    LicenseCancel {
        license: u64,
    },
    LegacyLicenseCancel {
        seller: String,
        buyer: String,
        equipment: String,
    },
    NavyBuild {
        hull: String,
        variant: Option<String>,
        #[serde(default)]
        name: String,
        port: u32,
        dockyards: u32,
    },
    NavyRefit {
        ship: u64,
        hull: String,
        variant: Option<String>,
        dockyards: u32,
    },
    NavyWorkPause {
        id: u64,
        paused: bool,
    },
    NavyWorkCancel {
        id: u64,
    },
    NavyRepairLimit {
        limit: u32,
    },
    NavyRepairPause {
        ship: u64,
        paused: bool,
    },
    NavyPortRepair {
        port: u32,
        priority: u8,
        enabled: bool,
    },
    FleetRepairPolicy {
        fleet_id: u32,
        priority: u8,
        split: bool,
    },
    FleetAggression {
        fleet_id: u32,
        level: u8,
    },
    NavyRefitScuttle {
        id: u64,
    },
    ResearchStart {
        slot: u8,
        technology: String,
    },
    ResearchStartWithMio {
        slot: u8,
        technology: String,
        organization: String,
    },
    ResearchTeamChange {
        slot: u8,
        organization: Option<String>,
    },
    ResearchCancel {
        slot: u8,
    },
    SpecialProjectStart {
        facility: u32,
        project: String,
    },
    SpecialProjectCancel {
        facility: u32,
    },
    ScientistAssign {
        facility: u32,
        scientist: Option<String>,
    },
    ScientistRecruit {
        specialization: String,
    },
    ScientistSupport {
        scientist: String,
        facility: Option<u32>,
    },
    RaidCreate {
        raid_type: String,
        target: u32,
        source: u32,
        unit_kind: String,
        unit: u32,
        risk: u8,
    },
    RaidCreateShip {
        raid_type: String,
        target: u32,
        ship: u64,
        unit_kind: String,
        unit: u32,
        risk: u8,
    },
    MissileLauncherCreate {
        state: Option<u32>,
        ship: Option<u64>,
        slot: u32,
    },
    MissileLauncherLoad {
        launcher: u32,
        design: u32,
        amount: u32,
    },
    MissileLauncherUnload {
        launcher: u32,
        amount: u32,
    },
    MissileLaunch {
        launcher: u32,
        target: u32,
        amount: u32,
    },
    MissileProduction {
        equipment: String,
        factories: u32,
    },
    SamDefencePolicy {
        mode: String,
        target_types: Vec<String>,
    },
    SamDefenceLauncher {
        launcher: u32,
        enabled: bool,
    },
    FactionDoctrineSharing {
        folder: String,
        enabled: bool,
    },
    FactionTheaterSet {
        theater: u32,
        commander: u32,
        members: Vec<String>,
        regions: Vec<u16>,
    },
    FactionTheaterRemove {
        theater: u32,
    },
    IntelNetworkAssign {
        target: String,
        state: u32,
        operatives: Vec<u8>,
    },
    IntelNetworkRecall {
        target: String,
    },
    IntelNetworkQuiet {
        target: String,
        quiet: bool,
    },
    ArmyAbilityActivate {
        scope: String,
        id: u32,
        ability: String,
    },
    ArmyHqDeploy {
        scope: String,
        id: u32,
        template: u8,
        province: u32,
    },
    ArmyHqWithdraw {
        scope: String,
        id: u32,
    },
    ArmyHqProximity {
        scope: String,
        id: u32,
        proximity: u8,
    },
    ArmyHqRoot {
        scope: String,
        id: u32,
        root: u32,
    },
    ArmyHqRedeploy {
        scope: String,
        id: u32,
        division: u32,
    },
    VolunteersSend {
        target: String,
        divisions: Vec<u32>,
    },
    VolunteersRecall {
        target: String,
    },
    AirVolunteersSend {
        target: String,
        wing: u32,
    },
    AirVolunteersRecall {
        wing: u32,
    },
    RaidCreateCapturedLeader {
        raid_type: String,
        leader: u32,
        capture_id: u64,
        source: u32,
        unit_kind: String,
        unit: u32,
        risk: u8,
    },
    RaidLaunch {
        id: u32,
    },
    RaidCancel {
        id: u32,
    },
    FocusStart {
        focus: String,
    },
    FocusCancel,
    /// Prefer a land tactic (command power).
    PreferredTacticSet {
        tactic: String,
    },
    /// Recruit a corps commander (political power).
    ArmyLeaderRecruit,
    /// Promote a corps commander to field marshal (political power).
    ArmyLeaderPromote {
        character: u32,
    },
    /// Recruit a navy leader (political power).
    NavyLeaderRecruit,
    /// Give a medal to one of the country's divisions (command power).
    MedalAward {
        division: u32,
        medal: u16,
    },
    /// Annex a subject whose autonomy has run out (political power).
    SubjectAnnex {
        subject: String,
    },
    /// Convert factories of a state into the other kind.
    FactoryConvert {
        state: u32,
        to_military: bool,
        count: u16,
    },
    FocusBypass {
        focus: String,
    },
    ProductionSet {
        line_id: u32,
        factories: u32,
    },
    ProductionAdd {
        equipment: String,
        factories: u32,
    },
    ProductionDesignAdd {
        design: u32,
        factories: u32,
    },
    ProductionRetool {
        line_id: u32,
        design: u32,
    },
    ProductionConversion {
        line_id: u32,
        source: Option<u32>,
    },
    LandDesign {
        equipment: String,
        name: String,
        parent: Option<u32>,
        modules: BTreeMap<String, String>,
        upgrades: BTreeMap<String, u32>,
        organization: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        inherit_mio: bool,
    },
    GameRuleSet {
        rule: String,
        option: String,
    },
    ProductionRemove {
        line_id: u32,
    },
    EventChoose {
        event: String,
        option: u16,
    },
    Advance {
        days: u32,
    },
    ArmyCreate {
        name: String,
        divisions: Vec<u32>,
    },
    ArmyRename {
        army_id: u32,
        name: String,
    },
    ArmyDelete {
        army_id: u32,
    },
    ArmyAssign {
        army_id: u32,
        divisions: Vec<u32>,
    },
    ArmyUnassign {
        divisions: Vec<u32>,
    },
    ArmyGeneral {
        army_id: u32,
        general: Option<u32>,
    },
    ArmyExercise {
        army_id: u32,
        exercising: bool,
    },
    /// An army's own plan: hold a front against `enemy`, or move to `province`.
    ArmyPlan {
        army_id: u32,
        enemy: Option<String>,
        province: Option<u32>,
    },
    ArmyPlanExecute {
        army_id: u32,
        executing: bool,
    },
    DivisionsDirective {
        divisions: Vec<u32>,
        directive: crate::sim::TacticalDirective,
    },
    ArmyGroupCreate {
        name: String,
    },
    ArmyGroupRename {
        group_id: u32,
        name: String,
    },
    ArmyGroupDelete {
        group_id: u32,
    },
    ArmyGroupMarshal {
        group_id: u32,
        marshal: Option<u32>,
    },
    ArmyGroupAssign {
        group_id: u32,
        armies: Vec<u32>,
    },
    ArmyGroupUnassign {
        army_id: u32,
    },
    BattlePlanCreate {
        line_kind: String,
        points: Vec<u32>,
        divisions: Vec<u32>,
        parent: Option<u32>,
    },
    BattlePlansExecute {
        execute: bool,
    },
    BattlePlanDelete {
        plan_id: u32,
    },
    DivisionsMove {
        divisions: Vec<u32>,
        target: u32,
    },
    DivisionsFront {
        divisions: Vec<u32>,
        enemy: String,
    },
    DivisionsRelease {
        divisions: Vec<u32>,
    },
    DiplomacyJustify {
        target: String,
    },
    DiplomacyCancelJustification,
    DiplomacyDeclareWar {
        target: String,
    },
    PeaceDemand {
        defeated: String,
        state: u32,
        recipient: String,
        action: String,
    },
    PeaceWithdraw {
        defeated: String,
        state: u32,
    },
    PeaceSubmit {
        defeated: String,
    },
    PeaceSkip {
        defeated: String,
    },
    PeaceDone {
        defeated: String,
    },
    DiplomacyBreakNonAggression {
        target: String,
    },
    DiplomacyImproveRelations {
        target: String,
        enabled: bool,
    },
    DiplomacyEmbargo {
        target: String,
        enabled: bool,
    },
    DiplomacyRecallAttache {
        target: String,
    },
    DiplomacyReleaseCountry {
        target: String,
        puppet: bool,
    },
    SubjectAutonomy {
        subject: String,
        increase: bool,
    },
    ExileReinstate {
        exile: String,
    },
    ExileEquip {
        exile: String,
    },
    MarketOffer {
        equipment: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<u32>,
        amount: u32,
        price: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        captured: bool,
    },
    MarketBuy {
        seller: String,
        equipment: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<u32>,
        amount: u32,
        factories: u8,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        captured: bool,
    },
    MarketCancel {
        contract: u32,
    },
    NavalInvasionCreate {
        target: u32,
        divisions: Vec<u32>,
    },
    NavalInvasionExecute {
        plan: u32,
    },
    NavalInvasionCancel {
        plan: u32,
    },
    AirInvasionCreate {
        target: u32,
        divisions: Vec<u32>,
    },
    AirInvasionTransports {
        plan: u32,
        wings: Vec<u32>,
    },
    AirInvasionExecute {
        plan: u32,
    },
    AirInvasionCancel {
        plan: u32,
    },
    AirborneFlightCancel {
        flight: u64,
    },
    Paradrop {
        division: u32,
        target: u32,
    },
    ScorchedEarth {
        state: u32,
    },
    LawSet {
        idea: String,
    },
    ConscriptionSet {
        law: crate::sim::ConscriptionLaw,
    },
    MilitarySpiritSet {
        idea: String,
    },
    DecisionTake {
        decision: String,
    },
    MissionComplete {
        mission: String,
    },
    TargetedDecisionTake {
        category: String,
        decision: String,
        country: Option<String>,
        state: Option<u32>,
    },
    TargetedMissionComplete {
        category: String,
        decision: String,
        country: Option<String>,
        state: Option<u32>,
    },
    DoctrineGrand {
        doctrine: String,
    },
    DoctrineSub {
        track: String,
        doctrine: String,
    },
    MioAssign {
        line_id: u32,
        organization: Option<String>,
    },
    MioUnlockTrait {
        organization: String,
        trait_token: String,
    },
    MioPolicy {
        organization: String,
        policy: Option<String>,
    },
    OccupationLaw {
        target: Option<String>,
        law: u16,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateCell {
    pub column: u8,
    pub row: u8,
    pub unit: String,
}
fn template_normal_priority() -> u8 {
    crate::sim::DivisionTemplate::PRIORITY_NORMAL
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateDraft {
    pub name: String,
    pub battalions: Vec<TemplateCell>,
    #[serde(default)]
    pub support: Vec<String>,
    #[serde(default = "template_normal_priority")]
    pub priority: u8,
    #[serde(default)]
    pub foreign_equipment: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AircraftBatch {
    pub model: Option<u32>,
    pub count: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LendLeaseOrder {
    pub equipment: String,
    pub model: Option<u32>,
    pub quantity: Option<u32>,
    pub production_share_per_mille: Option<u32>,
    pub frequency: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LicenseSelection {
    BaseEquipment { equipment: String },
    Equipment { design: u32 },
    Naval { hull: String, version: Option<String> },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActionRequest {
    pub command_id: String,
    pub player_revision: u64,
    pub action: Action,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Query {
    pub topic: String,
    pub search: String,
    pub offset: usize,
    pub limit: Option<usize>,
    pub available_only: bool,
    pub raid_type: Option<String>,
    pub target: Option<u32>,
    pub target_leader: Option<u32>,
    pub target_capture: Option<u64>,
    pub organization: Option<String>,
}

#[cfg(any(feature = "gui", test))]
pub fn describe_action(action: &Value, loc: &Loc) -> String {
    if let Some(text) = action_text::describe(action, loc) {
        return text;
    }
    let (key, name, number) = match action["kind"].as_str().unwrap_or("") {
        "research_start" => ("ENGINE_AI_RESEARCH", "technology", "slot"),
        "research_cancel" => ("ENGINE_AI_RESEARCH_CANCEL", "", "slot"),
        "focus_start" => ("ENGINE_AI_FOCUS", "focus", ""),
        "focus_cancel" => ("ENGINE_AI_FOCUS_CANCEL", "", ""),
        "production_set" => ("ENGINE_AI_PRODUCTION", "", "line_id"),
        "production_add" => ("ENGINE_AI_PRODUCTION_ADD", "equipment", ""),
        "production_remove" => ("ENGINE_AI_PRODUCTION_REMOVE", "", "line_id"),
        "event_choose" => ("ENGINE_AI_EVENT", "event", "option"),
        "advance" => ("ENGINE_AI_ADVANCE", "", ""),
        _ => return String::new(),
    };
    let name = loc.resolve(action[name].as_str().unwrap_or(""));
    let number = action[number].as_u64().map(|n| n.to_string()).unwrap_or_default();
    let count = action["factories"].as_u64().or(action["days"].as_u64()).map(|n| n.to_string()).unwrap_or_default();
    loc.template(key, &[("NAME", &name), ("NUMBER", &number), ("COUNT", &count)])
}
