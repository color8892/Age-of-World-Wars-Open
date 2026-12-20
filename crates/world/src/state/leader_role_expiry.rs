use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LeaderRoleExpiry {
    pub owner: u16,
    pub character: String,
    pub ideology: String,
    pub due_hour: u64,
}

crate::serde_saveable!(LeaderRoleExpiry);
