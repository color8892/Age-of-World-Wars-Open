//! Narrow command-client and diagnostic facts shared with application entry points.

#[derive(Clone, Debug)]
pub struct DivisionIntelInspection {
    pub id: u32,
    pub owner: u16,
    pub province: u32,
    pub kind: Option<aoww_world::types::DivisionKind>,
    pub strength: Option<u16>,
    pub organization: Option<u16>,
    pub template_index: Option<u8>,
    pub template_name: Option<String>,
    pub experience: Option<u16>,
    pub army_id: Option<u16>,
    pub front_enemy: Option<u16>,
    pub move_target: Option<u32>,
    pub manual: Option<bool>,
}

/// Civilian, army, navy and air technology results. `None` means the observer
/// has no entitlement to that field; an empty `Some` is a known empty list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignResearchIntel {
    pub completed_counts: [Option<u32>; 4],
    pub completed: [Option<Vec<String>>; 4],
    pub current: [Option<Vec<String>>; 4],
}

pub struct StateInspection {
    pub index: usize,
    pub id: u32,
    pub owner: u16,
    pub factories: [i32; 3],
    pub capital: u32,
    pub provinces: Vec<u32>,
    pub scorched: bool,
}

#[derive(Clone, Copy)]
pub struct DivisionMotion {
    pub next: u32,
    pub progress_m: i32,
}

pub struct AirWingOrderView {
    pub wing_type: aoww_world::types::AirWingType,
    pub count: u32,
    pub target_zone: Option<u16>,
}

pub struct FleetOrderView {
    pub target_zone: Option<u16>,
}

#[derive(Clone, Copy)]
pub enum MapUnitOrder {
    AirTarget(u32),
    AirRebase(u32),
    AirDeploy(aoww_world::types::AirWingType),
    AirDeployBatch(aoww_world::types::AirWingType, Option<u32>, u32),
    FleetTarget(u32),
    FleetRebase(u32),
    FleetDeploy(bool),
    TrainingDeploy(u16, u16),
    ArmyFront(u32),
    ArmyMove(u32),
    SelectionFront,
    SelectionMove,
}

pub enum MapUnitOrderBlock {
    AirOutOfRange,
    /// The state has no airfield the country may use.
    NoAirBase,
    NavyOutOfRange,
    NeedEnemy,
}
