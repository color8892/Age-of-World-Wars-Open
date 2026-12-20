use super::busiest_exporters;

#[test]
fn a_busy_late_owner_displaces_a_small_exporter_without_changing_the_cap() {
    let counts = [16, 16, 16, 16, 16, 16, 16, 16, 15, 800, 160, 72];
    let mut next = 0;
    let ranges = counts.map(|count| {
        let start = next;
        next += count;
        (start, next)
    });
    assert_eq!(busiest_exporters(&ranges, |owner| owner != 9), vec![10, 11, 0, 1, 2, 3, 4, 5]);
    assert_eq!(busiest_exporters(&ranges, |owner| owner >= 8), vec![9, 10, 11]);
    assert!(busiest_exporters(&ranges, |_| false).is_empty());
}

#[test]
fn workers_keep_transitive_rail_sharers_together_and_refuse_unknown_permissions() {
    let jobs: Vec<_> =
        (0u16..6).map(|owner| super::Exporter { owner, range: (0, 32), budget: 100, hulls: 10, record: false, prior: None }).collect();
    let mut allowed: Vec<_> = (0..6).map(|i| vec![i]).collect();
    allowed[0].push(3);
    allowed[2].extend([3, 5]);
    let disjoint = super::partition(&jobs, &allowed, 8).unwrap();
    assert_eq!(disjoint.count, 3);
    let slots = disjoint.assignments;
    assert_eq!(slots[0], slots[2]);
    assert_eq!(slots[0], slots[3]);
    assert_eq!(slots[0], slots[5]);
    assert_ne!(slots[0], slots[1]);
    assert_ne!(slots[1], slots[4]);
    assert_ne!(slots[0], slots[4]);
    assert!(super::partition(&jobs, &allowed, 1).is_none());
    allowed[1].extend([2, 4]);
    assert!(super::partition(&jobs, &allowed, 8).is_none());
    allowed[1] = vec![u16::MAX];
    assert!(super::partition(&jobs, &allowed, 8).is_none());
}
