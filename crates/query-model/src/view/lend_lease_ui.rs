//! Sender-owned lend-lease choices and editable order terms, without application actions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LendLeaseTerm {
    pub equipment: String,
    pub model: u32,
    pub amount: u32,
    pub share: bool,
    pub frequency: String,
}
#[derive(Clone, Debug, Default)]
pub struct LendLeaseChoice {
    pub equipment: String,
    pub model: u32,
    pub name: String,
    pub stock: i64,
    pub share_allowed: bool,
    pub blocked: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct LendLeasePanel {
    pub owner: u16,
    pub target: u16,
    pub target_tag: String,
    pub choices: Vec<LendLeaseChoice>,
    pub current: Vec<LendLeaseTerm>,
    pub active: bool,
    pub blocked: Option<String>,
}
