use super::*;

#[test]
fn resource_metadata_preserves_order_defaults_and_partial_entries() {
    let (root, warnings) =
        crate::pdx::parse("resources = { coal = { cic = 0.25 convoys = 0.4 } steel = { cic = 0.5 } unknown = { cic = 10 } }");
    assert!(warnings.is_empty());
    let data = parse_resources(&root);
    assert_eq!(data.units_per_factory(COAL), 4);
    assert_eq!(data.convoys_per_unit(COAL), 0.4);
    assert_eq!(data.units_per_factory(STEEL), 2);
    assert_eq!(data.convoys_per_unit(STEEL), 0.1);
    assert_eq!(data.units_per_factory(OIL), 8);
    assert_eq!(data.cic.len(), N);
    assert_eq!(parse_resources(&crate::pdx::parse("").0).cic, ResourceData::default().cic);
}

#[test]
fn state_resources_keep_missing_zero_and_ignore_unknown_keys() {
    let (root, warnings) = crate::pdx::parse("resources = { coal = 9 oil = 2 steel = 7 unknown = 999 }");
    assert!(warnings.is_empty());
    assert_eq!(parse(root.get_block("resources")), [2, 0, 0, 0, 7, 0, 9]);
    assert_eq!(parse(None), [0; N]);
}
