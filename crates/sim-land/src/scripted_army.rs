//! Army rewards bypass training but share the normal template and division identifiers.
use crate::{LandHost, division_template::template_from_oob_with_units};
use aoww_data::history_oob::OobTemplate;
use aoww_types::CountryId;
use aoww_world::{FULL, World};
pub fn script_deployment_allowed(w: &World, owner: CountryId, province: u32) -> bool {
    w.st.land.get(province as usize).copied().unwrap_or(false) && w.controller.get(province as usize).copied() == Some(owner)
}

pub fn grant_script_template(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    source: &OobTemplate,
    priority: u8,
) -> Result<(), &'static str> {
    let templates = w.training_state.templates.get(owner.index()).ok_or("invalid owner")?;
    if templates.iter().any(|t| t.name == source.name) {
        return Ok(());
    }
    if templates.len() >= 256 {
        return Err("template index limit");
    }
    let next = w.training_state.next_template_id.checked_add(1).ok_or("template id overflow")?;
    let mut template = template_from_oob_with_units(source, w.training_state.next_template_id, &w.st.unit_data);
    template.priority = priority;
    w.training_state.add_template(owner.index(), template, next);
    host.refresh_template_combat_of(w, owner);
    Ok(())
}

pub fn grant_script_divisions(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    template: &str,
    province: u32,
    count: u32,
    equipment: f32,
    experience: f32,
) -> Result<(), &'static str> {
    let templates = w.training_state.templates.get(owner.index()).ok_or("invalid owner")?;
    let index = templates.iter().position(|t| t.name == template).ok_or("missing template")?;
    if index > u8::MAX as usize || !script_deployment_allowed(w, owner, province) {
        return Err("invalid deployment");
    }
    if count > 10_000 || w.army_command.next_div_id.checked_add(count).is_none() {
        return Err("division count or id overflow");
    }
    let kind = templates.get(index).ok_or("missing template")?.kind;
    // These are script-granted forces, independent of the training queue.
    for _ in 0..count {
        let mut division = host.new_division(w, owner, province, kind, aoww_types::cast::to_u8(index));
        division.strength = aoww_types::cast::f32_to_i32((equipment * FULL as f32).round());
        division.exp = aoww_types::cast::f32_to_u16((experience * 10_000.0).round());
        w.divisions.push(division);
    }
    Ok(())
}
