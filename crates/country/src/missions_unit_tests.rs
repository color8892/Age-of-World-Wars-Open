use super::*;

#[test]
fn missions_round_trip() {
    let mut s = MissionState::new(2, 3);
    s.active_missions[1].push(ActiveMission { mission_idx: 2, days_left: 30 });
    s.mission_activation_seen[0][1] = true;
    s.mission_ever_activated[1][2] = true;
    let mut w = Bin::writer();
    s.state(&mut w, 2);
    let mut back = MissionState::new(2, 0);
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r, 2);
    r.done().unwrap();
    assert_eq!(back, s);
}
