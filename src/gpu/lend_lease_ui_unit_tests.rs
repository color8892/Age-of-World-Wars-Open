use super::*;
use crate::view::lend_lease_ui::LendLeaseChoice;
fn fixture() -> LendLeasePanel {
    LendLeasePanel {
        target: 1,
        target_tag: "POL".into(),
        choices: vec![
            LendLeaseChoice {
                equipment: "infantry_equipment".into(),
                model: 42,
                name: "own".into(),
                share_allowed: true,
                ..Default::default()
            },
            LendLeaseChoice { equipment: "fuel".into(), model: 0, ..Default::default() },
        ],
        ..Default::default()
    }
}
#[test]
fn lend_lease_editor_preserves_model_identity_exclusive_amount_modes_and_native_frequencies() {
    let p = fixture();
    let mut s = LendLeaseUi::open(&p);
    click(&mut s, &p, "ll_add_0").unwrap();
    click(&mut s, &p, "ll_more100").unwrap();
    let Action::LendLease { lines, .. } = click(&mut s, &p, "ll_apply").unwrap().unwrap() else { panic!() };
    assert_eq!(lines[0].model, Some(42));
    assert_eq!(lines[0].quantity, Some(101));
    assert_eq!(lines[0].production_share_per_mille, None);
    assert_eq!(lines[0].frequency, "once");
    click(&mut s, &p, "ll_mode").unwrap();
    for _ in 0..20 {
        click(&mut s, &p, "ll_more100").unwrap();
    }
    click(&mut s, &p, "ll_frequency").unwrap();
    click(&mut s, &p, "ll_frequency").unwrap();
    let Action::LendLease { lines, .. } = click(&mut s, &p, "ll_apply").unwrap().unwrap() else { panic!() };
    assert_eq!(lines[0].quantity, None);
    assert_eq!(lines[0].production_share_per_mille, Some(1000));
    assert_eq!(lines[0].frequency, "daily");
    click(&mut s, &p, "ll_add_1").unwrap();
    click(&mut s, &p, "ll_mode").unwrap();
    assert!(!s.lines[1].share);
}
#[test]
fn lend_lease_editor_loads_existing_lines_and_freezes_pending_or_stale_models() {
    let mut p = fixture();
    p.active = true;
    p.current =
        vec![LendLeaseTerm { equipment: p.choices[0].equipment.clone(), model: 42, amount: 3, share: false, frequency: "monthly".into() }];
    let mut s = LendLeaseUi::open(&p);
    s.pending = true;
    assert!(click(&mut s, &p, "ll_apply").unwrap().is_none());
    click(&mut s, &p, "ll_remove").unwrap();
    assert_eq!(s.lines, p.current);
    s.pending = false;
    assert!(matches!(click(&mut s, &p, "ll_cancel_agreement").unwrap(), Some(Action::LendLeaseCancel { .. })));
    p.choices.remove(0);
    assert!(click(&mut s, &p, "ll_apply").is_err());
    assert_eq!(s.lines, p.current);
}
