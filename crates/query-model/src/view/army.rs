//! Semantic army-panel views, without simulation objects or presentation text.

#[derive(Clone, Debug)]
pub struct ArmyPanelView {
    pub armies: Vec<ArmyView>,
    pub groups: Vec<ArmyGroupView>,
    pub commanders: Vec<CommanderView>,
    pub tactics: Vec<BattleTacticView>,
}

#[derive(Clone, Debug)]
pub struct ArmyView {
    pub id: u32,
    pub name: String,
    pub general_name_key: Option<String>,
    pub commander_health: Option<LeaderHealthView>,
    pub divisions: usize,
    pub division_capacity: Option<usize>,
    pub plan: Option<ArmyPlanView>,
    pub executing: bool,
    pub exercising: bool,
    pub group_name: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ArmyPlanView {
    Front { enemy: Option<ArmyEnemyView> },
    Move,
}

#[derive(Clone, Debug)]
pub struct ArmyEnemyView {
    pub id: u16,
    pub name_key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ArmyGroupView {
    pub id: u32,
    pub name: String,
    pub marshal_name_key: Option<String>,
    pub commander_health: Option<LeaderHealthView>,
    pub armies: usize,
    pub army_capacity: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct CommanderView {
    pub health: Option<LeaderHealthView>,
    pub id: u32,
    pub name_key: String,
    pub field_marshal: bool,
    pub skills: CommanderSkills,
    pub assignment: Option<CommanderAssignment>,
}

#[derive(Clone, Debug)]
pub struct CommanderSkills {
    pub attack: u8,
    pub defense: u8,
    pub planning: u8,
    pub logistics: u8,
}

#[derive(Clone, Debug)]
pub enum CommanderAssignment {
    Army(String),
    Group(String),
}

#[derive(Clone, Debug)]
pub struct BattleTacticView {
    pub province: usize,
    pub attacker_tactic_key: Option<String>,
    pub defender_tactic_key: Option<String>,
    pub phase: BattlePhaseView,
}

#[derive(Clone, Debug)]
pub enum BattlePhaseView {
    Standard,
    Named(String),
}

pub use aoww_types::LeaderHealthView;
