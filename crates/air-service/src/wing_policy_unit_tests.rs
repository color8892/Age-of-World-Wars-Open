use super::*;

#[test]
fn proportional_share_handles_zero_total_and_validates_names() {
    assert_eq!(proportional_share(100, 1, 0), 0);
    assert_eq!(proportional_share(100, 3, 4), 75);
    let rows = vec![AirWingName { wing: 1, name: "JG 52".into() }, AirWingName { wing: 2, name: "StG 2".into() }];
    assert!(air_wing_name_rows_valid(&rows, |id| id == 1 || id == 2));
    assert!(!air_wing_name_rows_valid(&rows, |id| id == 1));
    assert_eq!(region_recovery_hours_for_gain(0.5, 0.25, 24), 0.75);
    assert!((bomber_defence_scale(0.3) - 0.7).abs() < 1e-6);
    assert_eq!(air_region_recovery_subtype(vec![(vec!["fighter".into()], 10)], 10), Some("fighter"));
    assert_eq!(air_region_recovery_subtype(vec![(vec!["fighter".into()], 5)], 10), None);
}
