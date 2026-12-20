use super::*;

#[test]
fn aggregate_tracks_supported_unsupported_and_nonfinite_sums() {
    let mut catalog = BTreeMap::<String, (BTreeMap<String, f32>, Vec<String>)>::new();
    catalog.insert(
        "seawolf".into(),
        (BTreeMap::from([("navy_submarine_attack_factor".into(), 0.2), ("unknown_key".into(), 1.0)]), vec!["unparsed".into()]),
    );
    catalog.insert("overflow_a".into(), (BTreeMap::from([("naval_speed_factor".into(), f32::MAX)]), vec![]));
    catalog.insert("overflow_b".into(), (BTreeMap::from([("naval_speed_factor".into(), f32::MAX)]), vec![]));

    let out = aggregate_naval_admiral_traits(vec!["seawolf".into(), "mystery".into(), "overflow_a".into(), "overflow_b".into()], |name| {
        catalog.get(name).map(|(m, u)| (m, u.as_slice()))
    });
    assert_eq!(out.applied_traits, vec!["seawolf"]);
    assert_eq!(out.unknown_traits, vec!["mystery"]);
    assert_eq!(out.modifiers.get("navy_submarine_attack_factor"), Some(&0.2));
    assert!(!out.modifiers.contains_key("naval_speed_factor"));
    assert_eq!(out.unsupported, vec!["seawolf.unknown_key", "seawolf.unparsed", "sum.naval_speed_factor"]);
}
