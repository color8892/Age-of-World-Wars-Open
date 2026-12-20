//! Restricted draft and row values for the equipment designers.
use aoww_world::{KINDS, state::division_template::DivisionTemplate};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct TankDraft {
    pub equipment: String,
    pub parent: Option<u32>,
    pub name: String,
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
    /// Stable team token, resolved again when submitting the draft.
    pub mio: Option<String>,
    /// Omission in the original tank command inherits the parent's team.
    pub inherit_mio: bool,
}

#[derive(Clone, Default)]
pub struct AirDraft {
    pub airframe: String,
    pub parent: Option<u32>,
    /// Stable organization token; omission inherits the parent's team when deriving.
    pub mio: Option<String>,
    pub name: String,
    pub modules: BTreeMap<String, String>,
}

pub struct AirMioChoice {
    pub token: String,
    pub name: String,
}

#[derive(Clone)]
pub struct ModelPolicyDraft {
    pub index: u8,
    pub expected: DivisionTemplate,
    pub kind: usize,
    pub design: u32,
    pub order: Vec<u32>,
    pub blocked: Vec<u32>,
    pub automatic: bool,
    pub strict: bool,
}

pub struct ModelPolicyRow {
    pub id: u32,
    pub producer: u16,
    pub producer_keys: Vec<String>,
    pub producer_fallback: String,
    pub name: String,
    pub stock: i64,
    pub captured: i64,
    pub refusal: Option<&'static str>,
    pub production_ready: bool,
    pub obsolete: bool,
}

pub struct DivisionDesignerStats {
    pub equipment: [i64; KINDS],
    pub manpower: i64,
    pub training_days: u16,
    pub xp_cost: i32,
    pub army_experience: i32,
}

pub struct SupportChoice {
    pub enabled: bool,
    pub unlocked: bool,
    pub compatible: bool,
    pub allowed: bool,
}
