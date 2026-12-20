//! Player-party production licensing projections. Foreign inventories are not exposed.
use aoww_economy::equipment_market::LicenseSource;

#[derive(Clone, Debug)]
pub struct LicenseSeller {
    pub tag: String,
    pub access: bool,
    pub access_blocked: Option<String>,
}
#[derive(Clone, Debug)]
pub struct LicenseModel {
    pub label: String,
    pub source: LicenseSource,
    /// Current buyer-specific fee at the ordinary request factor (1.0).
    pub daily_factories: i64,
    pub blocked: Option<String>,
}
#[derive(Clone, Debug)]
pub struct LicenseRequestRow {
    pub id: u64,
    pub buyer: String,
    pub seller: String,
    pub source: Option<LicenseSource>,
    pub factor: f64,
    pub can_reply: bool,
    pub accept_blocked: Option<String>,
}
#[derive(Clone, Debug)]
pub struct LicenseAccessRow {
    pub buyer: String,
    pub seller: String,
    pub can_revoke: bool,
}
#[derive(Clone, Debug)]
pub struct LicenseContractRow {
    pub id: u64,
    pub buyer: String,
    pub seller: String,
    pub source: LicenseSource,
    pub local_design: u32,
    pub active: bool,
    pub daily_factories: i64,
    pub remaining_days: u32,
}
#[derive(Clone, Debug)]
pub struct LegacyLicenseContractRow {
    pub buyer: String,
    pub seller: String,
    pub equipment: String,
    pub since: u32,
    pub cost_factor: f64,
    pub daily_factories: i64,
    pub remaining_days: u32,
    pub blocked: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct ProductionLicensesPanel {
    pub country: u16,
    pub revision: u64,
    pub sellers: Vec<LicenseSeller>,
    pub selected: Option<String>,
    pub models: Vec<LicenseModel>,
    pub access: Vec<LicenseAccessRow>,
    pub requests: Vec<LicenseRequestRow>,
    pub contracts: Vec<LicenseContractRow>,
    pub legacy_contracts: Vec<LegacyLicenseContractRow>,
}
