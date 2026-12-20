//! Public inspection API for the land simulation climate rules.
#[cfg(feature = "test-support")]
use super::{World, template_of};
#[cfg(feature = "test-support")]
pub(super) use aoww_sim_land::acclimatization::needs_tick;
pub use aoww_sim_land::acclimatization::template_gain;
#[cfg(feature = "test-support")]
pub(super) use aoww_sim_land::acclimatization::{recover_org, tick, winter_attrition_millionths};
use aoww_types::WeatherCondition;

#[derive(Debug, Clone, Copy)]
pub struct DivisionAcclimatizationInfo {
    pub progress: [f32; 2],
    pub template_gain_factor: [f32; 2],
    pub weather: WeatherCondition,
}
/// Bounded read-only inspection of one real division; no state mutation.
#[cfg(feature = "test-support")]
pub(crate) fn division_acclimatization_info(w: &World, id: u32) -> Option<DivisionAcclimatizationInfo> {
    let d = w.divisions.iter().find(|d| d.id == id)?;
    Some(DivisionAcclimatizationInfo {
        progress: d.acclimatization,
        template_gain_factor: template_of(&w.training_state.templates, d).map_or([0.0; 2], |t| template_gain(t, &w.st.unit_data)),
        weather: w.state_grid.weather.get(d.loc as usize).copied().unwrap_or(WeatherCondition::Clear),
    })
}
