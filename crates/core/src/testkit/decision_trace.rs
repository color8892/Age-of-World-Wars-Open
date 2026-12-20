use crate::{
    script::current_from_country,
    sim::{CountryId, World},
    targeted_decision_candidates::TargetId,
    targeted_decision_data::TargetedDecisionRecord,
};
use aoww_sim_politics::targeted_decision_runtime::TargetedFinishKind;
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Callback {
    pub owner: u16,
    pub decision: String,
    pub phase: u8,
    pub timer: Option<i32>,
    pub kind: TargetedFinishKind,
    pub from_country: u16,
    pub from_state: usize,
}

thread_local! {
    static ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CALLBACKS: RefCell<Vec<Callback>> = const { RefCell::new(Vec::new()) };
}

/// Called inside the actual FROM frame, immediately before run_effects.
pub(crate) fn observe_callback(w: &World, owner: u16, target: TargetId, record: &TargetedDecisionRecord, kind: TargetedFinishKind) {
    if !ENABLED.get() {
        return;
    }
    let row = crate::sim::targeted_runtime_state::targeted_runtime_instance(
        w,
        CountryId(owner),
        &record.category_id,
        &record.decision_id,
        target,
    )
    .expect("callback must keep its instance");
    CALLBACKS.with(|events| {
        events.borrow_mut().push(Callback {
            owner,
            decision: record.decision_id.clone(),
            phase: row.state,
            timer: row.timer,
            kind,
            from_country: current_from_country(w),
            from_state: crate::script::current_from_state(w).unwrap_or(usize::MAX),
        })
    });
}

/// Start observing on this test thread and drain any previous observations.
pub fn events() -> Vec<Callback> {
    ENABLED.set(true);
    CALLBACKS.with(|events| std::mem::take(&mut *events.borrow_mut()))
}
