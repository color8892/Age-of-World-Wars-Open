use crate::query::designers::DivisionDesignerQueries;
use aoww_core::sim::DivisionTemplate;
use aoww_core::units_data::UnitData;
#[test]
fn locked_original_support_can_be_removed_and_added_back_only_to_its_source() {
    let mut original = DivisionTemplate::standard_infantry();
    original.engineer = true;
    let mut other = original.clone();
    other.engineer = false;
    let templates = [original.clone(), other];
    let mut units = UnitData::default();
    units.sub_units.insert(
        "engineer".into(),
        aoww_core::units_data::SubUnit { name: "engineer".into(), is_support: true, active: Some(false), ..Default::default() },
    );
    let defines = aoww_core::defines::Defines::default();
    let tech = aoww_core::tech::TechData::default();
    let q = DivisionDesignerQueries::new(&units, &templates, &defines, 0, &tech, &[], None);
    let mut draft = original;
    draft.engineer = false;
    let retained = q.support_choice(&draft, Some(0), 1);
    assert!(!retained.enabled && retained.unlocked && retained.compatible && retained.allowed);
    for source in [None, Some(1), Some(255)] {
        assert!(!q.support_choice(&draft, source, 1).unlocked);
    }
    draft.engineer = true;
    assert!(q.support_choice(&draft, Some(0), 1).allowed, "removal remains possible");
}
