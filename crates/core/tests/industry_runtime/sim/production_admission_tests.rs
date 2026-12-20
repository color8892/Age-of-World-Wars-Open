//! Installed-data production admission and licensing.
use super::Command;
use super::CountryId;
use super::EquipmentType;
use super::WarMode;
use crate::sim::equipment_designs::set_production_design;
use aoww_core::testkit::steps::cancel_license;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native unlock/production catalog")]
fn native_production_selection_uses_same_unlocked_model_before_creation_and_after_license_removal() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("native data REQUIRED");
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    let c = buyer as usize;
    w.research.researched[c].fill(false);
    w.production.production_lines[c].clear();
    w.commerce.equipment_market.licenses.retain(|l| l.licensee != buyer);
    let before = crate::testkit::world_bytes(&w);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(buyer),
            equipment_type: EquipmentType::Artillery,
            factories: 1,
        }),
    );
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert!(aoww_core::testkit::steps::create_license(&mut w, seller, buyer, "artillery_equipment_2", 0.0));
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(buyer),
            equipment_type: EquipmentType::Artillery,
            factories: 1,
        }),
    );
    assert_eq!(
        crate::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(buyer), EquipmentType::Artillery)
            .unwrap()
            .equipment,
        "artillery_equipment_2"
    );
    assert_eq!(crate::sim::equipment_designs::line_profile(&w, c, &w.production.production_lines[c][0]).0, 400);
    cancel_license(&mut w, seller, buyer, "artillery_equipment_2");
    let before = crate::testkit::world_bytes(&w);
    let line = w.production.production_lines[c][0].id;
    assert!(set_production_design(&mut w, CountryId(buyer), line, 0).is_err());
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(buyer),
            equipment_type: EquipmentType::Artillery,
            factories: 1,
        }),
    );
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert!(!crate::sim::equipment_designs::production_line_technology_ready(
        &w,
        aoww_types::CountryId(buyer),
        &w.production.production_lines[c][0]
    ));
}
