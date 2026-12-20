use super::*;

#[test]
fn loading_wear_state_drops_the_derived_projection_error() {
    let mut state = TruckWearState {
        last_hour: Some(48),
        carry: vec![TruckWearCarry { hub: 3, owner: 1, model: 7, delta: -2, fraction: 0.25 }],
        source_error: Some("stale".into()),
        ..Default::default()
    };
    let mut w = Bin::writer();
    state.state(&mut w);
    let mut back = TruckWearState { source_error: Some("old".into()), ..Default::default() };
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r);
    assert!(!r.is_err());
    assert_eq!(back.source_error, None);
    state.source_error = None;
    assert_eq!(back, state);
    assert_eq!(back.carry[0].key(), (3, 1, 7, -2));
}
