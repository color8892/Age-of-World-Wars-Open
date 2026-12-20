//! Native finite-use design grants, consumed by the user-approved project rule:
//! one strongest matching discount; previews never spend a finite use.
use super::{Bin, CommandError, World};
use crate::sim::CountryId;
pub use aoww_world::state::design_template_bonuses::DesignTemplateBonus;

/// User-approved project policy: one strongest matching grant, then the
/// earliest stable id. Costs are hundredths of branch experience; callers
/// add their independent MIO fee after this preview.
pub(crate) fn design_template_bonus_preview(
    w: &World,
    owner: CountryId,
    equipment: &str,
    categories: &[String],
    base_xp: i32,
) -> Result<(i32, Option<u64>), CommandError> {
    if w.alive.get(owner.index()) != Some(&true) || base_xp < 0 {
        return Err(CommandError::Invalid("invalid design bonus owner or XP fee"));
    }
    let selected = w
        .countries
        .design_template_bonuses
        .iter()
        .filter(|r| {
            r.country == owner
                && r.uses > 0
                && r.equipment.iter().any(|selector| w.st.equipment.equipment_selector_matches(selector, equipment, categories))
        })
        .max_by(|a, b| a.cost_factor.total_cmp(&b.cost_factor).then_with(|| b.id.cmp(&a.id)));
    let Some(grant) = selected else {
        return Ok((base_xp, None));
    };
    if !grant.cost_factor.is_finite() || !(0.0..=1.0).contains(&grant.cost_factor) {
        return Err(CommandError::Invalid("invalid saved design discount"));
    }
    let cost = (base_xp as f64 * (1.0 - grant.cost_factor)).round();
    if !cost.is_finite() || cost < 0.0 || cost > i32::MAX as f64 {
        return Err(CommandError::Invalid("discounted design XP overflow"));
    }
    Ok((aoww_types::cast::f64_to_i32(cost), Some(grant.id)))
}

/// Commit only after the whole actual design action succeeds. Callers
/// stage the action atomically, so failed work never spends a finite use.
pub(crate) fn consume_design_template_bonus(w: &mut World, owner: CountryId, id: Option<u64>) -> Result<(), CommandError> {
    let Some(id) = id else {
        return Ok(());
    };
    let at = w
        .countries
        .design_template_bonuses
        .iter()
        .position(|r| r.id == id && r.country == owner && r.uses > 0)
        .ok_or(CommandError::Stale("selected design discount no longer available"))?;
    if let Some(bonus) = w.countries.design_template_bonuses.get_mut(at) {
        bonus.uses -= 1;
        if bonus.uses == 0 {
            w.countries.design_template_bonuses.remove(at);
        }
    }
    Ok(())
}

pub(crate) fn grant_design_template_bonus(
    w: &mut World,
    country: CountryId,
    name: String,
    mut equipment: Vec<String>,
    uses: u32,
    cost_factor: f64,
) -> Result<u64, String> {
    if w.alive.get(country.index()) != Some(&true)
        || uses == 0
        || !cost_factor.is_finite()
        || !(0.0..=1.0).contains(&cost_factor)
        || equipment.is_empty()
        || equipment.iter().any(|s| !w.st.equipment.equipment_selector_known(s))
    {
        return Err("invalid design template bonus or unknown equipment selector".into());
    }
    equipment.sort();
    equipment.dedup();
    let id = w.countries.next_design_template_bonus_id;
    let next = id.checked_add(1).filter(|_| id > 0).ok_or("design template bonus id overflow")?;
    w.countries.design_template_bonuses.push(DesignTemplateBonus { id, country: country.raw(), name, equipment, uses, cost_factor });
    w.countries.next_design_template_bonus_id = next;
    Ok(id)
}

pub(crate) fn design_template_bonuses_valid(world: &World) -> bool {
    world.countries.next_design_template_bonus_id > 0
        && world.countries.design_template_bonuses.windows(2).all(|w| matches!(w, [a, b] if a.id < b.id))
        && world.countries.design_template_bonuses.iter().all(|r| {
            r.id > 0
                && r.id < world.countries.next_design_template_bonus_id
                && (r.country as usize) < world.st.n_countries
                && !r.equipment.is_empty()
                && r.equipment.iter().all(|s| world.st.equipment.equipment_selector_known(s))
                && r.equipment.windows(2).all(|w| matches!(w, [a, b] if a < b))
                && r.uses > 0
                && r.cost_factor.is_finite()
                && (0.0..=1.0).contains(&r.cost_factor)
        })
}

pub(crate) fn clear_design_template_bonus_country(w: &mut World, c: u16) {
    w.countries.design_template_bonuses.retain(|r| r.country != c);
}

pub(crate) fn state_design_template_bonuses(w: &mut World, b: &mut Bin) {
    #[cfg(any(test, feature = "test-support"))]
    let start = b.schema_position();
    b.num(&mut w.countries.next_design_template_bonus_id);
    b.vec(&mut w.countries.design_template_bonuses);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(start, "design template bonuses");
    if !b.is_err() && !design_template_bonuses_valid(w) {
        b.fail("invalid design template bonuses");
    }
}
