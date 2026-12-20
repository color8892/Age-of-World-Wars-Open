use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DesignTemplateBonus {
    pub id: u64,
    pub country: u16,
    pub name: String,
    pub equipment: Vec<String>,
    pub uses: u32,
    pub cost_factor: f64,
}

crate::serde_saveable!(DesignTemplateBonus);
