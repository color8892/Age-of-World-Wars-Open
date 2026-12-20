//! Bind army reward effects to the live deployment and template callbacks.
use crate::sim::{CountryId, World, land_host::CORE_LAND_HOST};
use aoww_sim_land::scripted_army;
pub(crate) use scripted_army::script_deployment_allowed;

pub(crate) fn grant_script_template(
    w: &mut World,
    owner: CountryId,
    source: &crate::history_oob::OobTemplate,
    priority: u8,
) -> Result<(), &'static str> {
    scripted_army::grant_script_template(w, &CORE_LAND_HOST, owner, source, priority)
}
pub(crate) fn grant_script_divisions(
    w: &mut World,
    owner: CountryId,
    template: &str,
    province: u32,
    count: u32,
    equipment: f32,
    experience: f32,
) -> Result<(), &'static str> {
    scripted_army::grant_script_divisions(w, &CORE_LAND_HOST, owner, template, province, count, equipment, experience)
}
