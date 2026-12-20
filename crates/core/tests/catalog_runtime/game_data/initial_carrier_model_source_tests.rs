use super::initial_equipment_variants;
use aoww_core::pdx;
use std::collections::HashSet;
#[test]
fn initial_carrier_models_follow_active_dlc_dates_parent_order_and_keep_exact_payload() {
    let (b, _) = pdx::parse(
        r#"create_equipment_variant={name=Land type=small_plane_airframe_0} if={limit={has_dlc=Pack} create_equipment_variant={name=Deck type=cv_small_plane_airframe_0 modules={gun=one}}} else={create_equipment_variant={name=Fixed type=cv_fighter_equipment_0}} 1936.1.1={create_equipment_variant={name=Child type=cv_small_plane_airframe_0 parent_version=1 modules={gun=two}}} 1939.1.1={create_equipment_variant={name=Future type=cv_small_plane_airframe_1}}"#,
    );
    let got = initial_equipment_variants(&b, &HashSet::from(["Pack".into()]), (1936, 1, 1));
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].get("create_equipment_variant").unwrap().as_block().unwrap().get_str("name"), Some("Land"));
    let first = got[1].get("create_equipment_variant").unwrap().as_block().unwrap();
    assert_eq!(first.get_str("name"), Some("Deck"));
    assert_eq!(first.get("modules").unwrap().as_block().unwrap().get_str("gun"), Some("one"));
    let child = got[2].get("create_equipment_variant").unwrap().as_block().unwrap();
    assert_eq!(child.get_str("name"), Some("Child"));
    assert_eq!(child.get_str("parent_version"), Some("1"));
    let without = initial_equipment_variants(&b, &HashSet::new(), (1935, 12, 31));
    assert_eq!(without.len(), 2);
    assert_eq!(without[1].get("create_equipment_variant").unwrap().as_block().unwrap().get_str("name"), Some("Fixed"));
}
