use super::date_hour;
#[test]
fn native_expiry_dates_are_absolute_and_malformed_clocks_fail_closed() {
    assert_eq!(date_hour("1936.1.2.3"), Ok(27));
    assert_eq!(date_hour("1935.12.31"), Ok(0));
    for invalid in ["1936.0.1", "1936.2.29", "1936.4.31", "1936.1.1.24", "1936.1.1.1.1", "bad", "-9223372036854775808.1.1"] {
        assert!(date_hour(invalid).is_err(), "{invalid}");
    }
}
