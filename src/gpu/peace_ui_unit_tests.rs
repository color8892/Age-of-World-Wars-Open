use super::{page_size, reason_label, row_count};
use crate::sim::PeaceAction;
use crate::view::presentation::{PeaceDemandView, PeaceStateView, PeaceView};

fn demand(recipient: u16) -> PeaceDemandView {
    PeaceDemandView { recipient, recipient_tag: "TAG".into(), action: PeaceAction::Take, cost: 10.0, reason: None }
}

fn state(state_id: u32, demand_count: usize) -> PeaceStateView {
    PeaceStateView {
        index: 0,
        state_id,
        civilian: 0,
        military: 0,
        dockyards: 0,
        demands: (0..demand_count).map(|i| demand(i as u16)).collect(),
        bids: Vec::new(),
        can_withdraw: false,
    }
}

fn peace_view(states: Vec<PeaceStateView>) -> PeaceView {
    PeaceView {
        defeated: 1,
        appearance: None,
        remaining_days: 30,
        states,
        turn: 0,
        participants: Vec::new(),
        submit_reason: None,
        done_reason: None,
    }
}

#[test]
fn page_size_clamps_minimum_and_maximum_height() {
    assert_eq!(page_size(0), 1);
    assert_eq!(page_size(260), 1);
    assert_eq!(page_size(312), 1);
    assert_eq!(page_size(364), 2);
    assert_eq!(page_size(700), 8);
    assert_eq!(page_size(1440), 8);
}

#[test]
fn row_count_treats_zero_demand_states_as_one_row() {
    assert_eq!(row_count(&peace_view(vec![])), 0);
    assert_eq!(row_count(&peace_view(vec![state(10, 0)])), 1);
    assert_eq!(row_count(&peace_view(vec![state(10, 0), state(20, 3), state(30, 1)])), 5);
}

#[test]
fn reason_label_translates_known_reasons_only_when_chinese() {
    let known = [
        ("conference not found", "和平會議已結束"),
        ("not a conference participant", "當前國家不能繼續參與"),
        ("turn already submitted", "本輪已經提交"),
        ("invalid demand", "這項和平要求當前不可用"),
        ("invalid peace demand", "這項和平要求當前不可用"),
        ("invalid state", "這項和平要求當前不可用"),
        ("state already awarded", "該州已經得標"),
        ("demand already held", "我方已經持有該州的要求"),
        ("insufficient conference score", "和平會議分數不足"),
        ("no demand to withdraw", "該州沒有可撤回的要求"),
    ];
    for (raw, zh) in known {
        assert_eq!(reason_label(raw, true), zh);
        assert_eq!(reason_label(raw, false), raw);
    }
    assert_eq!(reason_label("custom reason", true), "custom reason");
    assert_eq!(reason_label("custom reason", false), "custom reason");
}
