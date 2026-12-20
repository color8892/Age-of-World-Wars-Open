//! Country progression and day-boundary settlement.
use super::{World, hot_profile};
use crate::country_ai::try_country_ai;
use crate::diplomacy::tick_diplomacy_requests;
use crate::script::event_dispatch::fire_events;
use crate::script::event_dispatch::fire_periodic_on_actions;
use crate::script::event_dispatch::roll_random_events;
use crate::sim::aces::tick_aces;
use crate::sim::air_war_score::decay_bombing_war_score;
use crate::sim::attache::tick_attaches;
use crate::sim::branch_doctrine_mastery::tick_daily_doctrine_mastery;
use crate::sim::branch_experience::tick_daily_branch_experience;
use crate::sim::civil_war::tick_civil_wars;
use crate::sim::cryptology::tick_ciphers;
use crate::sim::decision_lifecycle::refresh_decision_modifiers_at_day_boundary;
use crate::sim::doctrine_progress::tick_doctrine_ai;
use crate::sim::elections::tick_elections;
use crate::sim::hourly::settle_current_military_deadlines;
use crate::sim::idea_lifecycle::tick_ideas;
use crate::sim::intel_sources::tick_intel_source_pools;
use crate::sim::intelligence_coordination::tick_ai_plan_sharing;
use crate::sim::leaders::tick_leader_experience;
use crate::sim::lend_lease_ai::tick_lend_lease_ai;
use crate::sim::licenses::tick_licenses;
use crate::sim::market::tick_market;
use crate::sim::market_ai::tick_market_ai;
use crate::sim::mio::tick_mios;
use crate::sim::naval_invasion::tick_naval_invasions;
use crate::sim::occupation::return_control;
use crate::sim::occupation::tick_resistance_activity;
use crate::sim::opinion_amounts::tick_opinion_decay;
use crate::sim::opinion_modifiers::tick_opinion_expiry;
use crate::sim::paradrop::tick_paradrops;
use crate::sim::power_balance::tick_power_balance;
use crate::sim::production::burn_fuel;
use crate::sim::relations::tick_license_replies;
use crate::sim::relations::tick_relations;
use crate::sim::resistance_rules::resistance_inputs_checked;
use crate::sim::special_projects::tick_special_project_ai;
use crate::sim::training_missions::tick_training_missions;
use crate::sim::value_flags::tick_value_flags;
use crate::sim::wargoals::expire_wargoals;
use crate::sim::world_army::tick_army_experience;
use crate::sim::world_decisions::expire_decisions;
use crate::sim::world_decisions::tick_missions;
use crate::sim::world_map_state::fire_state_control_changed;
use crate::sim::world_technology::focuses;

/// Runs `$step`, adding its wall time to the named profiling scope when `AOWW_RUNTIME_PROFILE` is on.
macro_rules! timed {
    ($name:literal, $step:expr) => {{
        let _scope = hot_profile::runtime_enabled().then(|| hot_profile::named($name));
        $step
    }};
}

pub(super) fn run_country_phase(w: &mut World, observe: &mut dyn FnMut(&str, &World)) -> Result<(), String> {
    {
        let _runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::CountryAI);
        timed!("country_ai try_country_ai", try_country_ai(w)?);
        observe("national_ai", w);
    }
    {
        let _runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::CountryFocusResearch);
        timed!("country_focus focuses", focuses(w));
        timed!("country_focus research", crate::sim::world_technology::research(w));
        timed!("country_focus doctrines", tick_doctrine_ai(w));
    }
    let runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::CountryCallbacks);
    timed!("cb fire_state_control_changed", fire_state_control_changed(w));
    timed!("cb tick_elections", tick_elections(w));
    timed!("cb fire_periodic_on_actions", fire_periodic_on_actions(w));
    timed!("cb roll_random_events", roll_random_events(w));
    timed!("cb fire_events", fire_events(w));
    timed!("cb expire_decisions", expire_decisions(w));
    timed!("cb tick_targeted_decisions", crate::sim::targeted_decisions::tick_targeted_decisions(w));
    timed!("cb tick_civil_wars", tick_civil_wars(w));
    timed!("cb tick_exiles", crate::sim::exile::tick_exiles(w));
    timed!("cb tick_attaches", tick_attaches(w));
    timed!("cb tick_lend_lease", crate::sim::lend_lease::tick_lend_lease(w));
    timed!("cb tick_lend_lease_ai", tick_lend_lease_ai(w));
    timed!("cb tick_licenses", tick_licenses(w));
    timed!("cb tick_aces", tick_aces(w));
    timed!("cb tick_market", tick_market(w));
    timed!("cb tick_market_ai", tick_market_ai(w));
    timed!("cb tick_relations", tick_relations(w));
    timed!("cb tick_power_balance", tick_power_balance(w));
    timed!("cb tick_special_projects", crate::sim::special_projects::tick_special_projects(w));
    timed!("cb tick_raids", crate::sim::raids::execution::tick_raids(w));
    timed!("cb tick_special_project_ai", tick_special_project_ai(w));
    timed!("cb tick_license_replies", tick_license_replies(w));
    timed!("cb tick_mios", tick_mios(w));
    timed!("cb tick_missions", tick_missions(w));
    drop(runtime);
    Ok(())
}
pub(super) fn settle_day_boundary(w: &mut World) -> Result<(), String> {
    tick_intel_source_pools(w);
    aoww_sim_intel::command_power::accrue(w);
    tick_army_experience(w);
    tick_daily_branch_experience(w);
    tick_training_missions(w);
    tick_daily_doctrine_mastery(w);
    tick_leader_experience(w);
    crate::sim::world_army::tick_army_exercise(w);
    tick_paradrops(w);
    tick_naval_invasions(w);
    burn_fuel(w);
    crate::sim::world_intelligence::tick_intel(w);
    tick_ai_plan_sharing(w);
    settle_current_military_deadlines(w)?;
    tick_ciphers(w);
    return_control(w);
    resistance_inputs_checked(w)?;
    crate::sim::occupation::tick_occupation(w);
    tick_resistance_activity(w);
    crate::sim::state_recruitment::reconcile_state_recruitment(w)?;
    w.day += 1;
    decay_bombing_war_score(w);
    tick_opinion_decay(w)?;
    expire_wargoals(w);
    w.event_queue.script_military_hour = None;
    refresh_decision_modifiers_at_day_boundary(w);
    tick_value_flags(w);
    tick_diplomacy_requests(w);
    tick_opinion_expiry(w);
    tick_ideas(w);
    // Settle elapsed work with the saved prior rate, then snapshot current
    // targets/rates after exact day-boundary idea and variable expiries.
    crate::sim::state_recruitment::reconcile_state_recruitment(w)?;
    Ok(())
}
