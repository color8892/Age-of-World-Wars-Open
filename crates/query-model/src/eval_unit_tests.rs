use super::*;

#[test]
fn compare_reports_the_change_of_each_field_for_matching_rows_only() {
    let old = "day\ttag\tprovinces\n0\tGER\t10\t1\n90\tGER\t20\t2\n90\tFRA\t5\t5\n# comment\n";
    let now = vec!["90\tGER\t25\t1".to_string(), "90\tITA\t1\t1".to_string(), "180\tGER\t1\t1".to_string()];
    let out = compare(old, &now);
    assert_eq!(out.len(), 2, "a header and the one row present in both: {out:?}");
    assert_eq!(out[1], "90\tGER\t+5\t-1");
}

#[test]
fn score_truncates_factory_and_territory_weights_separately() {
    let mut side = SideResult { tag: "FRA".into(), fielded: 12, factories: 5, net_provinces: -19 };
    assert_eq!(side.score(), 13);
    side.net_provinces = 19;
    assert_eq!(side.score(), 15);
}
