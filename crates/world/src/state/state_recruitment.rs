use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StateRecruitment {
    pub direct_non_core: i64,
    pub claims: BTreeMap<u16, u64>,
    pub mobilization_day: Option<u32>,
    pub mobilization_holder: u16,
    pub rate_micro_per_day: f64,
    pub pending_target_micro: u64,
    pub eligible_target_micro: u64,
    pub budget_micro: u64,
    pub spent_micro: u64,
    pub budget_fraction: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateRecruitmentReport {
    pub target_micro: u64,
    pub daily_rate_micro: u64,
    pub daily_rate_submicro_billionths: u32,
    pub daily_budget_micro: u64,
    pub daily_spent_micro: u64,
    pub mobilized_micro: u64,
    pub own_mobilized_micro: u64,
    pub local_non_core_millionths: i64,
    pub non_core_access_millionths: u64,
}

#[derive(PartialEq)]
pub struct RecruitmentSourceSignature {
    sources: Result<Vec<(u16, Option<u64>, f64)>, String>,
    reserves: Vec<(i64, i64)>,
    claims: Vec<BTreeMap<u16, u64>>,
}
