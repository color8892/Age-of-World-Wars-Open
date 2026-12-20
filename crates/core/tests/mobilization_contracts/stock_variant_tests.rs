//! A native stock reward's explicit variant must not become anonymous output.
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::equipment_designs::grant_equipment_design;

use aoww_core::testkit::script;

#[test]
fn scripted_variant_name_preserves_exact_creator_model_through_grant_remove_and_aliases() {
    let (mut w, _, _, models, _) = crate::technology_levels_tests::named_fixture();
    let model = models[0];
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    let before = w.equipment.named_inventory.stock[0].count(model);
    let total = w.equipment.stockpiles[0][slot];
    for (name_field, amount, delta) in [
        ("variant_name = \"Named land base model\"", 3, 3),
        ("version_name = \"Named land base model\"", -1, 2),
        ("variant_name = \"Named land base model\" version_name = \"Named land base model\"", 1, 3),
    ] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!(
                "add_equipment_to_stockpile = {{ type = infantry_equipment_1 amount = {amount} producer = GER {name_field} }}"
            )),
            0,
        );
        assert_eq!(w.equipment.named_inventory.stock[0].count(model), before + delta);
        assert_eq!(w.equipment.stockpiles[0][slot], total + delta);
        assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    }
    let mut foreign = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), model).unwrap().clone();
    foreign.id = 0;
    foreign.version = 0;
    foreign.allow_without_tech = true;
    let foreign = grant_equipment_design(&mut w, CountryId(1), foreign, &Default::default(), &Default::default(), 0).unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_equipment_to_stockpile = { type = infantry_equipment_1 amount = 2 producer = POL variant_name = \"Named land base model\" }",
        ),
        0,
    );
    assert_eq!(w.equipment.named_inventory.stock[0].count(foreign), 2, "producer selects the exact foreign identity");
    assert_eq!(w.equipment.named_inventory.stock[0].count(model), before + 3);
    assert_eq!(w.equipment.stockpiles[0][slot], total + 5);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

#[test]
fn invalid_explicit_stock_variant_refuses_without_anonymous_fallback() {
    let (w, _, _, _, _) = crate::technology_levels_tests::named_fixture();
    for fields in [
        "variant_name = missing",
        "variant_name = { nested = 1 }",
        "variant_name = \"\"",
        "variant_name > \"Named land base model\"",
        "variant_name = \"Named land base model\" version_name = other",
        "variant_name = \"Named land base model\" variant_name = other",
        "variant_name = \"Named land base model\" producer = XXX",
    ] {
        let mut candidate = w.clone();
        let before = aoww_core::testkit::world_bytes(&candidate);
        aoww_core::script::effect_dispatch::run_effects(
            &mut candidate,
            &script(&format!("add_equipment_to_stockpile = {{ type = infantry_equipment_1 amount = 9 {fields} }}")),
            0,
        );
        assert!(aoww_core::testkit::world_bytes(&candidate) == before, "invalid explicit stock identity: {fields}");
    }
}
