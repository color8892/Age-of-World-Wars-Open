use super::{CountryId, EquipmentType};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum EconomyCommand {
    /// Modify or retool an existing production line.
    SetProductionLine {
        owner: CountryId,
        line_id: u32,
        equipment_type: EquipmentType,
        factories: u32,
    },
    /// Add a new production line.
    AddProductionLine {
        owner: CountryId,
        equipment_type: EquipmentType,
        factories: u32,
    },
    /// Start named-model production using the same validation as the CLI.
    AddDesignProduction {
        owner: CountryId,
        design_id: u32,
        factories: u32,
    },
    /// Retool to a named model, or to the line's default equipment when zero.
    SetProductionDesign {
        owner: CountryId,
        line_id: u32,
        design_id: u32,
    },
    /// Submit a player draft; the simulation rechecks configuration, technology and XP.
    CreatePlayerDesign {
        owner: CountryId,
        equipment: String,
        name: String,
        parent: Option<u32>,
        modules: std::collections::BTreeMap<String, String>,
        upgrades: std::collections::BTreeMap<String, u32>,
    },
    CreatePlayerDesignWithMio {
        owner: CountryId,
        equipment: String,
        name: String,
        parent: Option<u32>,
        modules: std::collections::BTreeMap<String, String>,
        upgrades: std::collections::BTreeMap<String, u32>,
        organization: Option<String>,
    },
    AttachMioPolicy {
        owner: CountryId,
        mio: u32,
        policy: Option<u16>,
    },
    /// Remove a production line.
    RemoveProductionLine {
        owner: CountryId,
        line_id: u32,
    },
    /// Queue `count` divisions of this template for training; the player
    /// then does all recruiting.
    Recruit {
        owner: CountryId,
        template: u8,
        count: u16,
    },
    /// As `Recruit`, with the template of one of the owner's subjects (its index in the subject's
    /// own list); the subject pays its level's share of the manpower. The division is the owner's.
    RecruitColonial {
        owner: CountryId,
        subject: CountryId,
        template: u8,
        count: u16,
    },
    /// Set the supply priority of a contiguous run in the training queue.
    SetTrainingPriority {
        owner: CountryId,
        index: u16,
        count: u16,
        priority: u8,
    },
    /// Pick a controlled state where this conveyor should deploy when ready.
    SetTrainingLocation {
        owner: CountryId,
        index: u16,
        count: u16,
        state: u32,
    },
    /// Add or remove one division from a specific contiguous training run.
    ResizeTrainingRun {
        owner: CountryId,
        index: u16,
        count: u16,
        increase: bool,
    },
    /// Remove this entry of the training queue, refunding what it took.
    CancelTraining {
        owner: CountryId,
        index: u16,
    },
    /// Queue `count` factories in this state (index in `states`); the
    /// player then does all construction.
    /// Add `count` projects of `kind` to the queue (a province for forts).
    Build {
        owner: CountryId,
        state: u32,
        province: u32,
        kind: aoww_country::ai::BuildingKind,
        count: u16,
    },
    /// Queue the conversion of `count` factories in this state into the other kind
    /// (`to_military`: civilian into military, otherwise the reverse).
    ConvertFactories {
        owner: CountryId,
        state: u32,
        to_military: bool,
        count: u16,
    },
    /// Queue one or more railway levels along a land route between provinces.
    BuildRailway {
        owner: CountryId,
        start: u32,
        target: u32,
        levels: u8,
    },
    /// Put damaged factories and forts ahead of new construction.
    QueueRepairs {
        owner: CountryId,
    },
    QueueStateRepairs {
        owner: CountryId,
        state: u16,
    },
    QueueCatalogConstruction {
        owner: CountryId,
        state: u32,
        province: u32,
        building: String,
        repair: bool,
        count: u16,
    },
    CancelCatalogConstruction {
        owner: CountryId,
        index: u16,
    },
    MoveCatalogConstruction {
        owner: CountryId,
        index: u16,
        up: bool,
    },
    /// Remove this entry of the construction queue.
    CancelBuild {
        owner: CountryId,
        index: u16,
    },
    /// Move this entry of the construction queue one place up (or down).
    MoveBuild {
        owner: CountryId,
        index: u16,
        up: bool,
    },
    /// Set a supply hub's 0..=2 motorization level, funding the change with trucks.
    SetHubMotorization {
        owner: CountryId,
        province: u32,
        level: u8,
    },
    /// Offer `amount` of `kind` (an `EquipmentType` index) on the equipment market at price level
    /// `price` (0 low, 1 normal, 2 high); 0 withdraws the offer.
    SetMarketOffer {
        owner: CountryId,
        kind: u8,
        amount: u32,
        price: u8,
    },
    /// Exact ordinary-stock LAND model listing; model zero uses legacy category rules.
    SetMarketModelOffer {
        owner: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        price: u8,
        captured: bool,
    },
    /// Sign a purchase contract with `seller` (see `World::check_purchase`).
    BuyFromMarket {
        owner: CountryId,
        seller: CountryId,
        kind: u8,
        amount: u32,
        factories: u8,
    },
    BuyModelFromMarket {
        owner: CountryId,
        seller: CountryId,
        kind: u8,
        model: u32,
        amount: u32,
        factories: u8,
        captured: bool,
    },
    /// End one of this country's purchase contracts.
    CancelPurchase {
        owner: CountryId,
        contract: u32,
    },
    /// Commit a named aircraft model of the aircraft designer: an airframe with `modules` (slot to
    /// module id) over its defaults.
    CreateAircraftDesign {
        owner: CountryId,
        airframe: String,
        name: String,
        modules: std::collections::BTreeMap<String, String>,
    },
    /// Commit an aircraft model with an optional industrial organization snapshot.
    CreateAircraftDesignWithMio {
        owner: CountryId,
        airframe: String,
        name: String,
        modules: std::collections::BTreeMap<String, String>,
        mio: Option<u32>,
    },
    DeriveAircraftDesign {
        owner: CountryId,
        parent: u32,
        name: String,
        modules: std::collections::BTreeMap<String, String>,
        mio: Option<u32>,
    },
    SetEquipmentConversion {
        owner: CountryId,
        line_id: u32,
        source: Option<u32>,
    },
    /// Buy 8 more units of `res` from `seller` on the trade market.
    AddTrade {
        owner: CountryId,
        seller: CountryId,
        res: u8,
    },
    /// Cancel all imports of `res` from `seller`.
    CancelTrade {
        owner: CountryId,
        seller: CountryId,
        res: u8,
    },
    /// Cancel every import of `res` (the resource card's cancel button).
    CancelTradesOf {
        owner: CountryId,
        res: u8,
    },
    /// Make one of this country's military industrial organizations (by token), or none, the
    /// manufacturer of a production line.
    AssignMio {
        owner: CountryId,
        line_id: u32,
        organization: Option<String>,
    },
    /// Spend a trait point of one of this country's organizations on a trait of its tree.
    UnlockMioTrait {
        owner: CountryId,
        organization: String,
        trait_token: String,
    },
}
