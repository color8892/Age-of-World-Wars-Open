//! The hourly SYSTEMS table is the one list the scheduler, the skip-ahead boundary and
//! the same-hour deadline drain read, so every stage needs exactly one row and no row
//! may be empty.
use aoww_core::sim::test_runtime::{hourly_registry, hourly_stages};

#[test]
fn every_drain_stage_has_exactly_one_registry_row() {
    let rows = hourly_registry();
    let stages = hourly_stages();
    assert!(!stages.is_empty());
    for stage in &stages {
        let count = rows.iter().filter(|row| row.stage.as_deref() == Some(stage.as_str())).count();
        assert_eq!(count, 1, "{stage} must appear exactly once in SYSTEMS");
    }
}

#[test]
fn every_registry_row_does_something_and_has_a_unique_name() {
    let rows = hourly_registry();
    for row in &rows {
        assert!(!row.name.is_empty(), "{row:?} has no name");
        assert!(row.stage.is_some() || row.due || row.next || row.every_hour, "{} does nothing", row.name);
        assert!(!row.due || row.next, "{} can be due without a next deadline to wake for", row.name);
        assert_eq!(rows.iter().filter(|other| other.name == row.name).count(), 1, "{} is listed twice", row.name);
    }
}
