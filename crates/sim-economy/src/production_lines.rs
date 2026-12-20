//! Production line mutations. Callers validate or cap factory assignments before editing.
use crate::equipment_conversion::remove_equipment_conversion;
use crate::equipment_designs::{bind_native_land_production, production_line_technology_ready, selected_anonymous_production_model};
use crate::factory_capacity::{production_line_change_efficiency, production_start_efficiency};
use crate::{CommandError, EconomyHost, EquipmentType, ProductionLine};
use aoww_types::CountryId;
use aoww_world::World;

pub fn add(w: &mut World, host: &dyn EconomyHost, owner: CountryId, kind: EquipmentType, factories: u32) -> Result<(), CommandError> {
    let c = owner.index();
    if c >= w.production.production_lines.len() {
        return Err(CommandError::invalid("invalid production owner"));
    }
    if kind.is_missile() {
        return Err(CommandError::forbidden("missile production requires a missile design; use missile_production"));
    }
    let next = w.production.next_line_id.checked_add(1).ok_or(CommandError::conflict("production line id exhausted"))?;
    if !kind.requires_native_land_model() && (kind.stock_slot().is_some() || kind == EquipmentType::Train) {
        selected_anonymous_production_model(w, host, owner, kind)?;
    }
    let design_id = if kind.requires_native_land_model() { bind_native_land_production(w, host, owner, kind)? } else { 0 };
    let start_efficiency = production_start_efficiency(w, c);
    if let Some(lines) = w.production.production_lines.get_mut(c) {
        lines.push(ProductionLine {
            id: w.production.next_line_id,
            equipment_type: kind,
            factories,
            efficiency: start_efficiency,
            progress: 0,
            penalty: 0,
            design_id,
            remaining: None,
        });
    }
    w.production.next_line_id = next;
    if let Some(manual) = w.production.production_manual.get_mut(c) {
        *manual = true;
    }
    Ok(())
}

pub fn set(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    line_id: u32,
    kind: EquipmentType,
    factories: u32,
) -> Result<(), CommandError> {
    let c = owner.index();
    let (index, current) = w
        .production
        .production_lines
        .get(c)
        .and_then(|lines| lines.iter().enumerate().find(|(_, l)| l.id == line_id).map(|(i, l)| (i, *l)))
        .ok_or(CommandError::not_found("production line"))?;
    if current.equipment_type != kind && !kind.requires_native_land_model() && (kind.stock_slot().is_some() || kind == EquipmentType::Train)
    {
        selected_anonymous_production_model(w, host, owner, kind)?;
    }
    if kind.requires_native_land_model() {
        if current.equipment_type == kind && current.design_id != 0 && !production_line_technology_ready(w, host, owner, &current) {
            return Err(CommandError::forbidden("production design technology or production condition is unavailable"));
        }
        let design = if current.equipment_type == kind && current.design_id != 0 {
            current.design_id
        } else {
            bind_native_land_production(w, host, owner, kind)?
        };
        if current.design_id != design {
            remove_equipment_conversion(w, owner, line_id);
        }
        let start = production_start_efficiency(w, c);
        let kept = production_line_change_efficiency(w, c, current.efficiency);
        if let Some(line) = w.production.production_lines.get_mut(c).and_then(|lines| lines.get_mut(index)) {
            retool_native(line, kind, design, start, kept);
            line.factories = factories;
        }
    } else {
        if kind.is_missile() && (current.equipment_type != kind || current.design_id == 0) {
            return Err(CommandError::forbidden("missile production requires an existing missile design"));
        }
        if current.equipment_type != kind {
            remove_equipment_conversion(w, owner, line_id);
        }
        let start = production_start_efficiency(w, c);
        if let Some(line) = w.production.production_lines.get_mut(c).and_then(|lines| lines.get_mut(index)) {
            retool_anonymous(line, kind, start);
            line.factories = factories;
        }
    }
    if let Some(manual) = w.production.production_manual.get_mut(c) {
        *manual = true;
    }
    Ok(())
}

fn retool_native(line: &mut ProductionLine, kind: EquipmentType, design: u32, start: u16, kept: u16) {
    if line.design_id != design {
        line.efficiency = start.max(kept);
        line.progress = 0;
        line.remaining = None;
    }
    line.equipment_type = kind;
    line.design_id = design;
}

fn retool_anonymous(line: &mut ProductionLine, kind: EquipmentType, start: u16) {
    if line.equipment_type != kind {
        line.efficiency = start;
        if line.design_id != 0 {
            line.progress = 0;
        }
        line.design_id = 0;
        line.remaining = None;
    }
    line.equipment_type = kind;
}

pub fn remove(w: &mut World, host: &dyn EconomyHost, owner: CountryId, line_id: u32) {
    remove_equipment_conversion(w, owner, line_id);
    if let Some(manual) = w.production.production_manual.get_mut(owner.index()) {
        *manual = true;
    }
    if let Some(lines) = w.production.production_lines.get_mut(owner.index()) {
        lines.retain(|l| l.id != line_id);
    }
    crate::mio::detach_mio_line(w, host, owner, line_id);
}

#[cfg(test)]
#[path = "production_line_tests.rs"]
mod tests;
