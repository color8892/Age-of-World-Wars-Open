use super::*;

#[test]
fn facility_and_scientist_round_trip() {
    let mut f =
        Facility { province: 12, specialization: 1, country: 2, scientist: Some(0), project: Some(3), days: 4000, ..Default::default() };
    let mut w = Bin::writer();
    f.state(&mut w);
    let mut r = Bin::reader(w.written().unwrap());
    let mut out = Facility::default();
    out.state(&mut r);
    r.done().unwrap();
    assert_eq!(out, f);
}
