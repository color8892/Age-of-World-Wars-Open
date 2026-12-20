#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveTargetedDecision {
    pub category_id: String,
    pub decision_id: String,
    pub target: aoww_types::TargetId,
    pub started_day: u32,
    pub end_day: u32,
    pub mission: bool,
}
