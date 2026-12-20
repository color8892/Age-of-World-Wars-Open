use super::*;
use aoww_data::decisions::{Category, Decision, DecisionData};
#[test]
fn stable_priority_and_source_order_ignore_missing_rows() {
    let mut data = DecisionData::default();
    data.categories = [0, 0, i32::MIN].map(|priority| Category { priority, ..Default::default() }).into();
    data.decisions = [1, 0, 1, 2, 3].map(|category| Decision { category, ..Default::default() }).into();
    let snap = Snapshot { decisions: vec![(3, 1, 4), (2, 2, 5), (1, 3, 6), (0, 4, 7), (4, 0, 0), (5, 0, 0)], ..Default::default() };
    use DecisionRow::{End, Header, Item};
    assert_eq!(
        decision_rows(&snap, &data),
        [Header(0), Item(1, 3, 6), End, Header(1), Item(2, 2, 5), Item(0, 4, 7), End, Header(2), Item(3, 1, 4), End]
    );
    assert_eq!(decision_max_scroll(&snap, &data), 8);
}

#[test]
fn offers_open_first_category_and_repeat_only_under_visible_duplicates() {
    use aoww_sim_politics::{
        targeted_decision_candidates::ResolutionStatus,
        targeted_decision_frontend::TargetedOffer,
        targeted_decision_runtime::{ResolvedCost, TargetedDuration, TargetedVerdict},
    };
    let mut data = DecisionData::default();
    data.categories = (0..3).map(|_| Category { id: "same".into(), ..Default::default() }).collect();
    data.decisions.push(Decision { category: 2, ..Default::default() });
    let offer = |category: &str| TargetedOffer {
        category: category.into(),
        decision: "d".into(),
        day: 1,
        target: None,
        target_key: String::new(),
        cost: ResolvedCost::None,
        duration: TargetedDuration::Immediate,
        cooldown_days: None,
        pool: ResolutionStatus::Complete,
        verdict: TargetedVerdict::Unknown,
        issues: vec![],
    };
    let snap = Snapshot { decisions: vec![(0, 0, 0)], targeted_offers: vec![offer("unknown"), offer("same")], ..Default::default() };
    use DecisionRow::{End, Header, Item, Offer};
    assert_eq!(decision_rows(&snap, &data), [Header(0), Offer(1), End, Header(2), Item(0, 0, 0), Offer(1), End]);
    assert_eq!(targeted_launch_selection(&snap, 1), Err("ENGINE_TARGETED_NO_TARGET"));
}
