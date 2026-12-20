use super::*;
use crate::runner::CommandRejection;
use crate::sim::CommandError;
use crate::sim::CountryId;
use std::collections::HashMap;

fn receipt(player: Option<u16>, error: Option<&str>) -> CommandReceipt {
    CommandReceipt {
        ticket: 7,
        index: 1,
        player,
        rejection: error.map(|error| CommandRejection {
            province: Some(42),
            context: "Operations::StartSpecialProject { owner: 0, facility: 12, project: 3 }".into(),
            reason: CommandError::io(error),
        }),
    }
}

#[test]
fn gui_notice_consumes_authoritative_reason_and_preserves_role_and_language() {
    let receipts = [receipt(Some(0), Some("facility busy")), receipt(Some(0), None), receipt(Some(1), Some("foreign refusal"))];
    let mut loc = Loc { language: "l_english".into(), entries: HashMap::new() };
    let notice = failure_notice(&loc, &receipts, 0).unwrap();
    assert!(notice.starts_with("Command refused:"));
    assert!(notice.contains("owner: 0, facility: 12, project: 3"));
    assert!(notice.contains("facility busy"));
    assert!(!notice.contains("foreign refusal"));
    loc.language = "l_simp_chinese".into();
    assert!(failure_notice(&loc, &receipts, 0).unwrap().starts_with("命令遭拒絕"));
}

#[test]
fn successful_receipts_are_quiet_and_global_refusals_remain_visible() {
    let loc = Loc { language: "l_english".into(), entries: HashMap::new() };
    assert!(failure_notice(&loc, &[receipt(Some(0), None)], 0).is_none());
    assert!(failure_notice(&loc, &[receipt(Some(1), Some("foreign refusal"))], 0).is_none());
    assert!(failure_notice(&loc, &[receipt(None, Some("invalid setup"))], 0).unwrap().contains("invalid setup"));
}

#[test]
fn multiple_refusals_remain_in_order_until_consumed_and_reset_clears_them() {
    let loc = Loc { language: "l_english".into(), entries: HashMap::new() };
    let mut notices = Notices::default();
    notices.extend([receipt(Some(0), Some("first refusal")), receipt(Some(0), None), receipt(Some(0), Some("second refusal"))], 0);
    assert!(notices.next(&loc, 0).unwrap().contains("first refusal"));
    assert!(!notices.is_empty());
    assert!(notices.next(&loc, 0).unwrap().contains("second refusal"));
    assert!(notices.next(&loc, 0).is_none());
    notices.extend([receipt(Some(0), Some("old session"))], 0);
    notices.clear();
    assert!(notices.next(&loc, 0).is_none());
    notices.extend([receipt(Some(0), Some("old role")), receipt(Some(1), Some("foreign refusal"))], 0);
    assert!(notices.next(&loc, 1).is_none());
}

#[test]
fn notice_queue_is_bounded_independently_of_successful_receipts() {
    let loc = Loc { language: "l_english".into(), entries: HashMap::new() };
    let mut notices = Notices::default();
    for i in 0..40 {
        notices.extend([receipt(Some(0), Some(&format!("refusal {i}"))), receipt(Some(0), None)], 0);
    }
    assert_eq!(notices.pending.len(), crate::runner::COMMAND_FEEDBACK_LIMIT);
    assert!(notices.next(&loc, 0).unwrap().contains("refusal 8"));
    assert!(notices.review(&loc, 1).is_none());
    let (msg, target) = notices.review(&loc, 0).unwrap();
    assert_eq!(target, Some(42));
    assert!(msg.contains("refusal 39"));
    assert!(notices.review(&loc, 0).unwrap().0.contains("refusal 38"));
    notices.clear();
    assert!(notices.review(&loc, 0).is_none());
}

#[test]
fn synthetic_runner_refusal_reaches_the_gui_notice_consumer() {
    use crate::runner::SimRunner;
    use crate::sim::{Command, OperationsCommand, WarMode};
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    let (world, _) = crate::testkit::world(WarMode::None);
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    runner.player.store(0, Ordering::Relaxed);
    let ticket = runner
        .command_with_ticket(Command::Operations(OperationsCommand::RecruitScientist { owner: CountryId(0), specialization: u8::MAX }));
    let barrier = runner.barrier();
    let deadline = Instant::now() + Duration::from_secs(10);
    let failures = loop {
        let mut p = runner.published.lock().unwrap();
        assert!(p.failure.is_none(), "runner failed: {:?}", p.failure);
        if p.completed_ticket >= barrier {
            assert!(p.command_receipts.iter().any(|receipt| receipt.ticket == ticket));
            break std::mem::take(&mut p.command_failures);
        }
        drop(p);
        assert!(Instant::now() < deadline, "command receipt did not publish");
        std::thread::sleep(Duration::from_millis(5));
    };
    let loc = Loc { language: "l_english".into(), entries: HashMap::new() };
    let notice = failure_notice(&loc, &failures, 0).unwrap();
    assert!(notice.contains("RecruitScientist"));
    assert!(notice.contains("owner: 0"));
    assert!(notice.contains("specialization: 255"));
    assert!(notice.contains("unknown specialization"));
    assert!(failure_notice(&loc, &runner.published.lock().unwrap().command_failures, 0).is_none(), "drained failures do not reappear");
}
