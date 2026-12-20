use super::super::{FULL, GameData, NONE, WarMode, World};
use crate::sim::advisor_traits::initialize_advisor_trait_roles;
use crate::sim::catalog_buildings::initialize_catalog_buildings;
use crate::sim::faction_membership::init_faction_rules;
use crate::sim::initial_carrier_aircraft::initialize_historical_carrier_aircraft;
use crate::sim::leader_role_expiry::init_leader_role_expiries;
use crate::sim::light_tank_recon::initialize_light_tank_recon;
use crate::sim::mio::init_mios;
use crate::sim::national_politics::initialize_focus_selection;
use crate::sim::naval_construction::naming_history::initialize_naval_history;
use crate::sim::naval_ships::initialize_naval_ships;
use crate::sim::nuclear::initialize_reactors;
use crate::sim::operative_recruitment::add_history_operatives;
use crate::sim::power_balance::set_power_balance;
use crate::sim::special_projects::initialize_historical_special_projects;
use crate::sim::special_projects::initialize_special_projects;
use crate::sim::state_recruitment::initialize_state_recruitment;
use crate::sim::stress::ForceScale;
use crate::sim::supply::seeds::rail_capacity_to_hubs;
use crate::sim::tech_sharing::tech_sharing_start;
use crate::sim::world_country::refresh_country_mods;
use crate::sim::world_country::refresh_line_costs;
use crate::sim::world_country::refresh_template_combat;
use crate::sim::world_decisions::init_missions;
use crate::sim::world_map_state::refresh_infra;
use crate::sim::world_map_state::update_weather;
pub(super) fn refresh(w: &mut World, data: &GameData, forces: ForceScale, war_mode: WarMode) {
    // Replay only selected array initializer AST, once, before derived/focus/mission/MIO gates read it.
    // Never replay complete country history: other typed fields are already initialized.
    for (country, history) in data.history.iter().enumerate() {
        for effect in &history.initial_arrays {
            crate::script::effect_dispatch::run_effects(w, effect, aoww_types::cast::to_u16(country));
        }
    }
    // A country's own core states work in full from the start (vanilla has no start-up ramp);
    // the others start at `state_eff`'s half and climb to their occupation cap.
    for i in 0..w.st.states.len() {
        let owner = w.state_owner.get(i).copied().unwrap_or(aoww_types::CountryId::NONE);
        if owner != NONE
            && crate::sim::world_map_state::state_has_core(w, owner, i)
            && let Some(eff) = w.state_grid.state_eff.get_mut(i)
        {
            *eff = FULL;
        }
    }
    // Derived modifiers, missions and startup helpers must all see the
    // DLC-qualified tree from the complete initial country state.
    initialize_catalog_buildings(w, data);
    initialize_focus_selection(w);
    initialize_advisor_trait_roles(w);
    refresh_infra(w);
    initialize_reactors(w, data);
    refresh_country_mods(w);
    // The recruitment targets read the country modifiers, so the opening grant waits for them;
    // granted before them, a target that the modifiers then lower is refunded from the reserve.
    initialize_state_recruitment(w);
    refresh_line_costs(w);
    refresh_template_combat(w);
    update_weather(w);
    init_missions(w);
    add_history_operatives(w, false);
    w.statecraft.tech_sharing.tech_sharing_groups = tech_sharing_start(w);
    init_mios(w);
    init_faction_rules(w, data);
    init_leader_role_expiries(w);
    initialize_special_projects(w, data);
    initialize_historical_special_projects(w, data);
    initialize_naval_history(w);
    for (c, h) in data.history.iter().enumerate() {
        if let Some((id, left, right, value)) = &h.power_balance {
            set_power_balance(w, aoww_types::cast::to_u16(c), id, left.as_deref(), right.as_deref(), *value);
        }
    }
    initialize_naval_ships(w, data, forces.navy);
    let report = initialize_historical_carrier_aircraft(w, data);
    for pending in report.pending {
        diag!("native initial carrier air: {pending}");
    }
    initialize_light_tank_recon(w, data);
    // This native general-history script creates only DLC-qualified HQ templates.
    if !data.countries.is_empty()
        && let Some(script) = &data.army_hq_history
    {
        crate::script::effect_dispatch::run_effects(w, script, 0);
    }
    // Vanilla starts with DEFAULT_STARTING_TRAIN_RATIO times the train
    // need of its reachable railway supply hubs.
    rail_capacity_to_hubs(w);
    let start_train_ratio = w.st.defines.default_starting_train_ratio;
    for (stock, &need) in w.equipment.train_stockpiles.iter_mut().zip(&w.logistics.train_need) {
        *stock = aoww_types::cast::f32_to_i64((need.max(0.0) * start_train_ratio).ceil());
    }
    // The AI's opening lines follow the same plan as its monthly rebalance, once the named
    // light-recon models have their lines and the trains their starting stock.
    crate::sim::world_country::rebalance_production(w);
    if matches!(war_mode, WarMode::Historical) {
        declare_history_wars(w, data);
    }
    // The new-game loader fires on_startup once; direct World::new users
    // (including tests) receive a world before startup effects.
    // Start with supply already spread out, as the game does on day one.
    for _ in 0..4 {
        crate::sim::supply::supply(w);
    }
}

/// The start date's `declare_war_on` of every country history whose `if` limits hold, through
/// the ordinary declaration (allies called, tension, `on_declare_war`). Later wars come from the
/// focuses, events and the country AI.
fn declare_history_wars(w: &mut World, data: &GameData) {
    for (c, history) in data.history.iter().enumerate() {
        let attacker = aoww_types::CountryId(aoww_types::cast::to_u16(c));
        for war in &history.wars {
            let Some(defender) = data.tag(&war.target) else { continue };
            if !war.limits.iter().all(|limit| crate::script::conditions::trigger(w, limit, attacker.raw()) == Some(true)) {
                continue;
            }
            if let Err(e) = crate::country_ai::diplomacy_war::declare_war_with_generator(
                w,
                attacker,
                aoww_types::CountryId(defender),
                war.kind.as_deref(),
                None,
            ) {
                diag!("history war {} -> {} not declared: {e}", data.countries.get(c).map_or("?", |k| k.tag.as_str()), war.target);
            }
        }
    }
}
