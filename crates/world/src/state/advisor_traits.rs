use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AdvisorRoleTraits {
    pub character: String,
    pub role: u32,
    pub token: String,
    pub slot: String,
    pub traits: Vec<String>,
    /// Exact explicit player appointment; plain history tokens can be ambiguous.
    pub appointed_owner: Option<u16>,
}

crate::serde_saveable!(AdvisorRoleTraits);

impl AdvisorRoleTraits {
    pub fn key(&self) -> (&str, u32) {
        (&self.character, self.role)
    }
}
