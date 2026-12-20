//! Compatibility paths must keep the same types after data moves to a leaf crate.

#[test]
fn former_core_data_paths_share_the_leaf_type_identity() {
    let weather: aoww_core::sim::WeatherCondition = aoww_types::WeatherCondition::MonsoonRain;
    let defines: aoww_core::defines::Defines = aoww_data::defines::Defines::default();
    assert_eq!(defines.air_weather(weather), defines.air_weather(aoww_types::WeatherCondition::MonsoonRain));

    let terrain: aoww_core::terrain::TerrainData = aoww_data::terrain::TerrainData::default();
    assert!(terrain.categories.is_empty());
    let resource: aoww_core::sim::res::ResourceData = aoww_types::res::ResourceData::default();
    let _: aoww_types::res::ResourceData = resource;
    assert_eq!(aoww_core::sim::NONE, aoww_types::NONE);
    assert_eq!(aoww_core::sim::res::NAMES, aoww_types::res::NAMES);
    let _: aoww_core::sim::PeaceRules = aoww_data::peace_data::PeaceRules::default();
    let _: aoww_core::sim::LicenseCatalog = aoww_data::license_data::LicenseCatalog::default();
    let _: aoww_core::sim::TechSharingData = aoww_data::technology_sharing_groups::TechSharingData::default();
    let _: aoww_core::land_tactics_catalog::TacticCatalog = aoww_tactics::land_tactics_catalog::TacticCatalog::default();
    assert_eq!(
        std::any::TypeId::of::<aoww_core::land_tactics_runtime::BattleTacticState>(),
        std::any::TypeId::of::<aoww_tactics::land_tactics_runtime::BattleTacticState>()
    );
    assert_eq!(
        std::any::TypeId::of::<aoww_core::land_tactics_runtime::PhaseName>(),
        std::any::TypeId::of::<aoww_tactics::land_tactics_runtime::PhaseName>()
    );
    assert_eq!(
        std::any::TypeId::of::<aoww_core::land_tactics_runtime::TacticStateStore>(),
        std::any::TypeId::of::<aoww_tactics::land_tactics_runtime::TacticStateStore>()
    );
    let _: aoww_core::modifiers::CountryMods = aoww_data::modifiers::CountryMods::default();
    let _: aoww_core::modifiers::FixedModifiers = aoww_data::modifiers::FixedModifiers::default();
    let _: aoww_core::modifiers::LicenseEquipmentMods = aoww_data::modifiers::LicenseEquipmentMods::default();
    let _: aoww_core::aircraft_catalog::AircraftCatalog = aoww_data::aircraft_catalog::AircraftCatalog::default();
    assert_eq!(
        std::any::TypeId::of::<aoww_core::aircraft_design_draft::AircraftDraft>(),
        std::any::TypeId::of::<aoww_data::aircraft_design_draft::AircraftDraft>()
    );
    assert_eq!(
        std::any::TypeId::of::<aoww_core::aircraft_design_validation::CommitPlan>(),
        std::any::TypeId::of::<aoww_data::aircraft_design_validation::CommitPlan>()
    );
}

#[test]
fn resource_parser_is_available_through_the_existing_sim_path() {
    let (block, warnings) = aoww_core::pdx::parse("resources = { steel = 7 coal = 11 } ");
    assert!(warnings.is_empty());
    assert_eq!(aoww_core::sim::res::parse(block.get_block("resources")), aoww_data::resources::parse(block.get_block("resources")));
    assert_eq!(aoww_core::sim::res::parse(block.get_block("resources"))[aoww_core::sim::res::COAL], 11);
}
