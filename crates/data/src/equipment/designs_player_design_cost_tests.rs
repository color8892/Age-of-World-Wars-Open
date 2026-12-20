use super::*;
#[test]
fn player_design_cost_operations_inheritance_fractional_override_and_unchanged_slots() {
    let mut data = EquipmentData::default();
    let (root, _) = pdx::parse(
        "base={category=gun} related={parent=base} other={category=gun} override={category=gun xp_cost=1.25} inherited={parent=override}",
    );
    for name in ["base", "related", "other", "override", "inherited"] {
        data.designs.insert_module(name, root.get_block(name).unwrap());
    }
    let plan = |name: &str| DesignPlan { modules: BTreeMap::from([("gun".into(), name.into())]), ..Default::default() };
    let rules = crate::defines::Defines::default();
    assert_eq!(data.design_module_xp(None, &plan("base"), &rules).unwrap(), 500);
    assert_eq!(data.design_module_xp(Some(&plan("base")), &plan("related"), &rules).unwrap(), 300);
    assert_eq!(data.design_module_xp(Some(&plan("base")), &plan("other"), &rules).unwrap(), 600);
    assert_eq!(data.design_module_xp(Some(&plan("base")), &plan("empty"), &rules).unwrap(), 100);
    assert_eq!(data.design_module_xp(Some(&plan("base")), &plan("base"), &rules).unwrap(), 0);
    assert_eq!(data.design_module_xp(None, &plan("inherited"), &rules).unwrap(), 125);
}
