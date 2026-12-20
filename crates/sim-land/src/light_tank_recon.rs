//! Historical light reconnaissance sources (the countries the start tables name) in newly created games.
use crate::LandHost;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::lots::EquipmentLots;
use aoww_types::CountryId;
use aoww_world::{FULL, World, template_of};

/// Called only while creating a new world. Loading replaces these fields
/// from the save and never reinterprets anonymous equipment from an old file.
pub fn initialize_light_tank_recon(
    w: &mut World,
    host: &dyn LandHost,
    // each target: the country and whether its historical designs keep an earlier tank radio without the technology
    targets: &[(CountryId, bool)],
    has_no_step_back: bool,
    run_history: &mut dyn FnMut(&mut World, CountryId),
) {
    for &(owner, grandfather_radio) in targets {
        let c = owner.index();
        if !w.training_state.templates.get(c).is_some_and(|templates| templates.iter().any(|t| t.has_extra_support("light_tank_recon"))) {
            continue;
        }
        let historical_start = w.equipment.equipment_designs.get(c).map_or(0, Vec::len);
        run_history(w, owner);
        if grandfather_radio {
            // Vanilla creates the 1936 M1/M2A2 with tank_radio_1 while
            // granting USA's radio technology only in its 1939 history.
            // Preserve those existing historical models with a narrowly
            // grandfathered module gate. This grants no research and does
            // not relax any newly authored design's requirements.
            let historical_radio: Vec<_> = w
                .equipment
                .equipment_designs
                .get(c)
                .and_then(|designs| designs.get(historical_start..))
                .into_iter()
                .flatten()
                .filter(|d| {
                    host.design_type_unlocked(w, owner, &d.plan.equipment)
                        && d.plan.complete
                        && !d.obsolete
                        && host.design_missing_modules(w, owner, d).as_slice() == ["tank_radio_1"]
                        && host.design_missing_upgrades(w, owner, d).is_empty()
                })
                .map(|d| d.id)
                .collect();
            w.equipment.allow_designs_without_tech(c, historical_start, &historical_radio);
        }
        if !has_no_step_back {
            // The non-designer path has fixed equipment stats, not a
            // historical modular variant. Use an actually researched
            // vanilla type and label it explicitly as a base model.
            for equipment in ["gw_tank_equipment", "light_tank_equipment_1", "light_tank_equipment_2", "light_tank_equipment_3"] {
                if !host.design_type_unlocked(w, owner, equipment) {
                    continue;
                }
                let mut design = EquipmentDesign { name: format!("{equipment} (base model)"), ..Default::default() };
                design.plan.equipment = equipment.to_owned();
                if let Some(id) = host.grant_equipment_design_ok(w, owner, design)
                    && host.design_production_kind_ok(w, owner, id)
                {
                    break;
                }
            }
        }
        // The first legal historical light model supplies this narrowly
        // represented starting role; the engine does not infer its exact
        // OOB model where the source file provides only a unit type.
        let Some(model) = w
            .equipment
            .equipment_designs
            .get(c)
            .and_then(|designs| {
                designs.iter().find(|d| {
                    d.kind == Some(EquipmentType::Tanks)
                        && w.st.equipment.archetype_of(&d.plan.equipment) == Some("light_tank_chassis")
                        && host.design_production_kind_ok(w, owner, d.id)
                })
            })
            .map(|d| d.id)
        else {
            continue;
        };
        w.production.assign_unset_tank_lines(c, model);
        let issued: Vec<_> = w
            .divisions
            .iter()
            .filter(|d| d.owner == owner)
            .filter_map(|d| {
                let t = template_of(&w.training_state.templates, d)?;
                if !t.has_extra_support("light_tank_recon") {
                    return None;
                }
                let amount = w.st.unit_data.get("light_tank_recon")?.need.get("light_tank_chassis")?;
                Some((d.id, d.strength, i64::from(*amount) * i64::from(d.strength) / i64::from(FULL)))
            })
            .collect();
        for (id, strength, count) in issued {
            // Initial OOB equipment is already implied by its strength.
            // Mark only that company's light chassis, creating no stock.
            let mut lots = EquipmentLots::default();
            if count > 0 {
                lots.0.insert(model, count);
            }
            host.assign_named_equipment(w, id, strength, lots);
        }
    }
}
