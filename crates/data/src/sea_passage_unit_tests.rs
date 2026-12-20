#[test]
fn malformed_policy_is_an_error_and_missing_named_policy_stays_closed() {
    let dir = std::env::temp_dir().join(format!("aoww-passage-loader-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("map")).unwrap();
    std::fs::write(
            dir.join("map/adjacencies.csv"),
            "From;To;Type;Through;start_x;start_y;stop_x;stop_y;rule\n1;2;sea;-1;0;0;0;0;TEST\n-1;-1;;-1;-1;-1;-1;-1;-1\n#Start;End;Type;Through;X;Y;X;Y;rule\n",
        )
        .unwrap();
    let rule = dir.join("map/adjacency_rules.txt");
    for malformed in
        ["adjacency_rule = { name = TEST friend = { army = yes }", "adjacency_rule = yes", "adjacency_rule = { friend = { army = yes } }"]
    {
        std::fs::write(&rule, malformed).unwrap();
        assert!(super::load(&dir).is_err(), "{malformed}");
    }
    std::fs::write(&rule, "adjacency_rule = { name = OTHER }").unwrap();
    let loaded = super::load(&dir).unwrap();
    assert_eq!(loaded[&(1, 2)].name, "TEST");
    assert!(loaded[&(1, 2)].rule.is_none());
    std::fs::remove_file(rule).unwrap();
    std::fs::remove_file(dir.join("map/adjacencies.csv")).unwrap();
    std::fs::remove_dir(dir.join("map")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
