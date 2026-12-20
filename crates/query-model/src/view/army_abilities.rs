//! Player-owned army ability scopes, native costs and current activation status.
#[derive(Clone, Debug, Default)]
pub struct ArmyAbilitiesPanel {
    pub owner: u16,
    pub hour: u64,
    pub command_power: i32,
    pub scopes: Vec<ArmyAbilityScopeView>,
}
#[derive(Clone, Debug)]
pub struct ArmyAbilityScopeView {
    pub kind: String,
    pub id: u32,
    pub name: String,
    pub commander: Option<u32>,
    pub commander_name_key: Option<String>,
    pub battalions: u32,
    pub abilities: Vec<ArmyAbilityView>,
}
#[derive(Clone, Debug)]
pub struct ArmyAbilityView {
    pub id: String,
    pub name_key: String,
    pub description_key: String,
    /// Hundredths of command power; None means the scope has no real commander.
    pub cost_cp: Option<i32>,
    pub duration_hours: Option<u64>,
    pub active_hours_left: u64,
    pub cooldown_hours_left: u64,
    pub strength_per_mille: u16,
    pub blocked: Option<String>,
    pub unsupported_modifiers: Vec<String>,
}
