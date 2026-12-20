use aoww_core::script::test_runtime::scorer_targets;
use aoww_types::CountryId;
use std::collections::BTreeSet;

#[test]
fn absent_scorer_array_does_not_hide_explicit_targets() {
    let (w, data) = crate::testkit::world(crate::sim::WarMode::None);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let request = crate::testkit::strict_script("target_array=global.missing targets={POL}");
    assert_eq!(scorer_targets(&w, &request, ger, CountryId(ger)), Some(BTreeSet::from([pol])));
}
