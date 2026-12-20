use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavyRoleRemoval {
    pub character: u32,
    pub id: String,
}

crate::serde_saveable!(NavyRoleRemoval);
