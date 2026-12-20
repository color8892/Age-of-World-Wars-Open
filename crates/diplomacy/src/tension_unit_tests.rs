use super::*;

#[test]
fn entries_round_trip_and_only_country_causes_take_a_target() {
    let mut log = vec![TensionEntry { day: 3, delta: -20, cause: TensionCause::Script, a: 1, b: 2, label: "threat".into() }];
    let mut w = Bin::writer();
    w.vec(&mut log);
    let mut back: Vec<TensionEntry> = Vec::new();
    let mut r = Bin::reader(w.written().unwrap());
    r.vec(&mut back);
    r.done().unwrap();
    assert_eq!(back, log);
    assert!(TensionCause::DeclareWar.takes_target());
    assert!(!TensionCause::Script.takes_target());
}
