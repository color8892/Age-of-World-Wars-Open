use super::*;

fn read(bytes: Vec<u8>) -> (EquipmentRewardSnapshot, bool) {
    let mut back = EquipmentRewardSnapshot::default();
    let mut r = Bin::reader(bytes);
    back.state(&mut r);
    let err = r.is_err();
    (back, err)
}

#[test]
fn reward_snapshot_round_trips_and_sums_grants() {
    let mut snap = EquipmentRewardSnapshot {
        grants: BTreeMap::from([
            (1, BTreeMap::from([("soft_attack".into(), 0.1)])),
            (3, BTreeMap::from([("soft_attack".into(), 0.2), ("reliability".into(), 0.05)])),
        ]),
    };
    let mut w = Bin::writer();
    snap.state(&mut w);
    let (back, err) = read(w.written().unwrap());
    assert!(!err);
    assert_eq!(back, snap);
    assert!((back.bonus("soft_attack") - 0.3).abs() < 1e-12);
    let only_first = EquipmentRewardSnapshot { grants: BTreeMap::from([(1, snap.grants[&1].clone())]) };
    assert!(snap.contains(&only_first));
    assert!(!only_first.contains(&snap));
}

#[test]
fn reward_snapshot_rejects_zero_id_and_empty_bonus() {
    for grants in [BTreeMap::from([(0, BTreeMap::from([("x".into(), 1.0)]))]), BTreeMap::from([(2, BTreeMap::new())])] {
        let mut snap = EquipmentRewardSnapshot { grants };
        let mut w = Bin::writer();
        snap.state(&mut w);
        assert!(w.is_err() || read(w.written().unwrap()).1);
    }
}
