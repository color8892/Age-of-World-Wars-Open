use super::{BTreeSet, CandidateContext, NamedArrayIds, ResolutionStatus, TargetId, resolve_candidates};
use aoww_data::targeted_decision_data::TargetedDecisionData;

#[test]
fn target_candidates_named_array_cannot_erase_unresolved_source_tokens() {
    let loader = TargetedDecisionData::from_str("fixture.txt", "cat = { d = { target_array = candidates state_target = no } }");
    let record = loader.find_record("cat", "d").unwrap();
    let mut desc = record.describe_targets();
    desc.unresolved.push("event_target:unresolved".into());
    let mut ctx = CandidateContext::default();
    ctx.named_arrays.insert("candidates".into(), NamedArrayIds::Country(BTreeSet::from([2])));
    let result = resolve_candidates(&desc, &ctx);
    assert_eq!(result.status, ResolutionStatus::Partial);
    assert_eq!(result.candidates, BTreeSet::from([TargetId::Country(2)]));
    assert_eq!(result.unresolved, ["event_target:unresolved"]);
    ctx.named_arrays.insert("candidates".into(), NamedArrayIds::Country(BTreeSet::new()));
    assert_eq!(resolve_candidates(&desc, &ctx).status, ResolutionStatus::Unknown);
}
