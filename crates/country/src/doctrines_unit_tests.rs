use super::*;

#[test]
fn doctrine_records_round_trip() {
    let mut progress = vec![DoctrineProgress {
        grand: "mobile".into(),
        track: "armor".into(),
        sub: "blitz".into(),
        mastery: 1250,
        unlocked: 2,
        milestone: true,
    }];
    let mut banks = vec![MasteryBank { owner: 3, grand: "mobile".into(), track: "armor".into(), milli: 400, remainder_micro: 250_000 }];
    let mut effects = vec![MasteryTimedEffect {
        owner: 3,
        start_day: 1,
        end_day: 30,
        last_day: Some(4),
        name: "drill".into(),
        daily_milli: 50,
        bonus: 0.25,
        ..MasteryTimedEffect::default()
    }];
    let mut w = Bin::writer();
    w.vec(&mut progress);
    w.vec(&mut banks);
    w.vec(&mut effects);
    let (mut p2, mut b2, mut e2): (Vec<DoctrineProgress>, Vec<MasteryBank>, Vec<MasteryTimedEffect>) = Default::default();
    let mut r = Bin::reader(w.written().unwrap());
    r.vec(&mut p2);
    r.vec(&mut b2);
    r.vec(&mut e2);
    r.done().unwrap();
    assert_eq!((p2, b2, e2), (progress, banks, effects));
}
