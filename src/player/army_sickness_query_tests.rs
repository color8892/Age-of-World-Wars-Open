use super::*;
#[test]
fn commander_query_exposes_actual_sickness_and_no_foreign_identity() {
    let (mut w, ch) = crate::testkit::leader_sickness_world();
    aoww_core::sim::world_day::step_day(&mut w);
    let rows = query(&w, 0, &Query { topic: "commanders".into(), ..Default::default() }, &|_| true, &|text| text.to_owned());
    let row = rows.iter().find(|r| r["id"] == ch).unwrap();
    assert_eq!(row["health"]["sick"], true);
    assert_eq!(row["health"]["cannot_use_abilities"], true);
    assert_eq!(row["health"]["skill_bonus_factor"], 0.5);
    let foreign = query(&w, 1, &Query { topic: "commanders".into(), ..Default::default() }, &|_| true, &|text| text.to_owned());
    assert!(foreign.iter().all(|r| r["id"] != ch));
}
