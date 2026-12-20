//! Country modifiers, advisors and production balance.
use super::World;
use crate::sim::mio::mio_research_pp_cost;

/// Political power (hundredths) to recruit a new corps commander.
pub(crate) const LEADER_RECRUIT_PP: i32 = 2_000;

#[path = "world_country/advisors_laws.rs"]
mod advisors_laws;
#[path = "world_country/modifiers_rebalance.rs"]
mod modifiers_rebalance;
#[path = "world_country/weekly_ticks.rs"]
mod weekly_ticks;
pub use advisors_laws::*;
pub(crate) use modifiers_rebalance::*;
pub(crate) use weekly_ticks::*;

pub use aoww_sim_intel::command_power::{command_power_cap, command_power_gain};

pub(crate) use aoww_world::shared_reads::stability_eff;

/// War support 0..1000 including modifiers from ideas.
pub(crate) fn war_support_eff(w: &World, c: u16) -> i32 {
    let m = w.countries.country_mods.get(c as usize).map_or(0.0, |m| m.war_support);
    let base_ws = w.politics.war_support.get(c as usize).copied().unwrap_or(0);
    (base_ws + aoww_types::cast::f32_to_i32(m * 1000.0)).clamp(0, 1000)
}

/// Political power a day: the base 2 plus the ideas' gain, times their factor (can be negative).
pub(crate) fn political_power_daily(w: &World, c: u16) -> f32 {
    let m = w.countries.country_mods.get(c as usize).copied().unwrap_or_default();
    (2.0 + m.political_power_gain) * (1.0 + m.political_power_factor)
        - m.political_power_cost
        - w.production
            .mio
            .mio_research_teams
            .iter()
            .filter(|t| t.0 == c)
            .filter_map(|t| crate::sim::mio::mio_research_team(w, aoww_types::CountryId(c), t.1))
            .map(|org| mio_research_pp_cost(w, org))
            .sum::<f32>()
        - mio_manufacturer_country_pp_cost(w, c)
}

#[cfg(feature = "test-support")]
pub fn weekly_manpower_tech_rows(st: &std::sync::Arc<super::Static>) -> Vec<(usize, bool)> {
    weekly_manpower_tech_cache(st).techs.clone()
}
