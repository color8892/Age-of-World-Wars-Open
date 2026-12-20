use super::*;

fn read(groups: &[&str], change: f64) -> Result<TechSharingState, String> {
    let mut s = TechSharingState::new(1);
    s.tech_sharing_groups[0].extend(groups.iter().map(|g| g.to_string()));
    s.tech_sharing_changes[0].insert("allied".into(), change);
    // Write the raw sections: the writer runs the same checks as a read.
    let mut w = Bin::writer();
    w.vec_len(&mut s.tech_sharing_groups, 1);
    w.vec_len(&mut s.tech_sharing_changes, 1);
    let mut back = TechSharingState::new(1);
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r, 1, |id| id == "allied");
    r.done().map(|()| back).map_err(String::from)
}

#[test]
fn known_groups_round_trip_and_unknown_or_zero_entries_fail() {
    let back = read(&["allied"], 0.25).unwrap();
    assert!(back.tech_sharing_groups[0].contains("allied"));
    assert_eq!(back.tech_sharing_changes[0]["allied"], 0.25);
    assert!(read(&["comintern"], 0.25).is_err());
    assert!(read(&["allied"], 0.0).is_err());
    assert!(read(&["allied"], f64::NAN).is_err());
}
