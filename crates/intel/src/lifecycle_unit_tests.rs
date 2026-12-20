use super::*;

const BOUNDS: LifecycleBounds = LifecycleBounds { countries: 2, day: 10, max_recruited: 3, recruitment_days: 30 };

fn check(s: &OperativeLifecycle) -> bool {
    s.is_valid(BOUNDS, |_| true, |_| true, |_| true, |t| (t == "known").then_some(Some(100)), |_, _| true)
}

#[test]
fn refresh_and_progress_limits() {
    let mut s = OperativeLifecycle { refresh: vec![OperativeRefresh { owner: 0, slot: 2, days_left: 30 }], ..Default::default() };
    assert!(check(&s));
    s.refresh[0].slot = 3;
    assert!(!check(&s));
    s.refresh.clear();
    s.progress.push(OperativeProgress {
        trait_xp: vec![OperativeTraitProgress { trait_id: "known".into(), xp_milli: 100 }],
        earned_traits: vec!["known".into()],
        ..Default::default()
    });
    assert!(check(&s));
    s.progress[0].trait_xp[0].xp_milli = 101;
    assert!(!check(&s));
    s.progress[0].trait_xp.clear();
    s.progress[0].earned_traits = vec!["unknown".into()];
    assert!(!check(&s));
}

#[test]
fn deaths_need_distinct_identities_and_a_foreign_captor() {
    let death = OperativeDeath { owner: 0, captor: 1, identity: Some(7), day: 3, ..Default::default() };
    let mut s = OperativeLifecycle { deaths: vec![death.clone()], ..Default::default() };
    assert!(check(&s));
    s.deaths.push(death.clone());
    assert!(!check(&s));
    s.deaths = vec![OperativeDeath { captor: 0, ..death }];
    assert!(!check(&s));
}
