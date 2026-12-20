pub mod exile_air {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{AirWingType, Bin, CommandError, CountryId, ExileAirCommand, World};
    pub use aoww_sim_politics::exile_air::{ExileAirCrew, ExileAirWing};

    pub fn exile_air_deployment_check(
        w: &World,
        owner: CountryId,
        exile: u16,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    ) -> Result<(), String> {
        aoww_sim_politics::exile_air::exile_air_deployment_check(w, &CORE_POLITICS_HOST, owner, exile, base_state, wing_type, count)
    }

    pub(crate) fn apply_exile_air(w: &mut World, command: &ExileAirCommand) -> Result<(), CommandError> {
        let ExileAirCommand::DeployExileAirWing { owner, exile, base_state, wing_type, count } = command;
        if let Err(error) = deploy_exile_air_wing(w, *owner, *exile, *base_state, *wing_type, *count) {
            diag!("exile air deployment refused: {error}");
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn deploy_exile_air_wing(
        world: &mut World,
        owner: CountryId,
        exile: CountryId,
        base_state: u16,
        wing_type: AirWingType,
        count: u32,
    ) -> Result<u32, CommandError> {
        aoww_sim_politics::exile_air::deploy_exile_air_wing(world, &CORE_POLITICS_HOST, owner, exile, base_state, wing_type, count)
            .map_err(CommandError::from)
    }

    pub(crate) fn settle_exile_air_crew_change(
        w: &mut World,
        wing: u32,
        batches: &[(Option<u32>, u32, u32)],
        return_removed: bool,
    ) -> Result<(), String> {
        aoww_sim_politics::exile_air::settle_exile_air_crew_change(w, wing, batches, return_removed)
    }

    pub(crate) fn disband_exile_air_crew(w: &mut World, wing: u32) -> Result<(), CommandError> {
        aoww_sim_politics::exile_air::disband_exile_air_crew(w, wing).map_err(CommandError::from)
    }

    pub(crate) fn retire_exile_air_country(w: &mut World, c: u16) {
        aoww_sim_politics::exile_air::retire_exile_air_country(w, c);
    }

    pub(crate) fn exile_air_valid(world: &World) -> bool {
        aoww_sim_politics::exile_air::exile_air_valid(world, &CORE_POLITICS_HOST)
    }

    pub(crate) fn state_exile_air(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::exile_air::state_exile_air(w, &CORE_POLITICS_HOST, b);
    }
}

pub mod occupation_rules {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CommandError, CountryId, World};

    pub fn occupation_law_visible(w: &World, owner: CountryId, law: u16) -> Option<bool> {
        aoww_sim_politics::occupation_rules::occupation_law_visible(w, &CORE_POLITICS_HOST, owner, law)
    }

    pub fn occupation_law_check(w: &World, owner: CountryId, target: Option<u16>, law: u16) -> Result<(), CommandError> {
        aoww_sim_politics::occupation_rules::occupation_law_check(w, &CORE_POLITICS_HOST, owner, target, law).map_err(CommandError::from)
    }
}

pub(crate) mod occupation_threshold_schedule {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{World, combat};

    #[cfg(feature = "test-support")]
    pub fn schedule_occupation_thresholds(w: &mut World) {
        aoww_sim_politics::occupation_threshold_schedule::schedule_occupation_thresholds(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn occupation_threshold_modifier(w: &World, state: usize, key: &str) -> f32 {
        aoww_sim_politics::occupation_threshold_schedule::occupation_threshold_modifier(w, &CORE_POLITICS_HOST, state, key)
    }

    pub(crate) fn effective_local_supply(w: &World) -> std::borrow::Cow<'_, [i32]> {
        aoww_sim_politics::occupation_threshold_schedule::effective_local_supply(w, &CORE_POLITICS_HOST)
    }

    pub(crate) fn controller_occupation_penalties(w: &World) -> Vec<combat::ControllerPenalty> {
        aoww_sim_politics::occupation_threshold_schedule::controller_occupation_penalties_raw(w, &CORE_POLITICS_HOST)
            .into_iter()
            .map(|(province, holder, speed, attrition, no_rail)| combat::ControllerPenalty { province, holder, speed, attrition, no_rail })
            .collect()
    }

    pub(crate) fn controlled_factory_cap(w: &World, state: usize) -> i32 {
        aoww_sim_politics::occupation_threshold_schedule::controlled_factory_cap(w, &CORE_POLITICS_HOST, state)
    }

    pub(crate) fn controlled_resource_bonus(w: &World, state: usize) -> f32 {
        aoww_sim_politics::occupation_threshold_schedule::controlled_resource_bonus(w, &CORE_POLITICS_HOST, state)
    }
}

pub(crate) mod occupation_world_runtime {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub(crate) use aoww_sim_politics::occupation_world_runtime::core_occupation_active;

    pub(crate) fn legacy_core_occupation_projection(w: &World, occupier: u16, occupied: u16, id: &str) -> Option<bool> {
        aoww_sim_politics::occupation_world_runtime::legacy_core_occupation_projection(w, &CORE_POLITICS_HOST, occupier, occupied, id)
    }

    pub(crate) fn occupation_selected_country(w: &World, state: usize) -> Option<u16> {
        aoww_sim_politics::occupation_world_runtime::occupation_selected_country(w, state)
    }

    pub(crate) fn occupation_selected_eligibility(w: &World, state: usize, occupier: u16) -> Option<bool> {
        aoww_sim_politics::occupation_world_runtime::occupation_selected_eligibility(w, &CORE_POLITICS_HOST, state, occupier)
    }

    pub(crate) fn state_occupation_runtime(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::occupation_world_runtime::state_occupation_runtime(w, b);
    }

    pub(crate) fn clear_occupation_runtime_country(w: &mut World, country: CountryId) {
        aoww_sim_politics::occupation_world_runtime::clear_occupation_runtime_country(w, country);
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn occupation_identity_candidate(w: &World, state: usize) -> Result<Option<u16>, String> {
        use crate::sim::NONE;
        use crate::sim::civil_war::original_tag_of;
        use crate::sim::resistance_rules::resistance_eligibility_for;
        let row = w.occupation.occupation_runtime.states.get(state).ok_or("invalid occupation state")?;
        let controller = crate::sim::world_map_state::state_holder(w, state);
        let selected = crate::occupation_identity::select_initial_identity(
            controller,
            w.state_owner[state].raw(),
            row.core_order.as_deref(),
            &w.state_grid.state_cores[state],
            |country| ((country as usize) < w.st.n_countries).then(|| original_tag_of(w, country)),
            |country| ((country as usize) < w.st.n_countries).then(|| w.state_owner.contains(&CountryId(country))),
            |occupier, occupied| {
                resistance_eligibility_for(w, state, occupier, occupied)
                    .ok_or_else(|| format!("unresolved candidate eligibility: state={state}, occupied={occupied}"))
            },
        )?;
        Ok(selected.map(|country| if country == NONE { NONE } else { original_tag_of(w, country) }))
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn rebuild_occupation_groups(w: &mut World) -> Result<(), String> {
        use crate::occupation_runtime::{CoreOccupationGroup, CountryPair};
        use crate::sim::NONE;
        use std::collections::BTreeMap;
        let mut members: BTreeMap<(u16, u16), Vec<u32>> = BTreeMap::new();
        for (state, row) in w.occupation.occupation_runtime.states.iter().enumerate() {
            let occupier = crate::sim::world_map_state::state_holder(w, state);
            if occupier == NONE {
                continue;
            }
            let occupied = row.selected.ok_or_else(|| format!("unresolved occupation identity: state={state}"))?;
            if occupied == NONE {
                continue;
            }
            let admitted = row.eligibility.ok_or_else(|| format!("unresolved occupation cache: state={state}"))?;
            if admitted {
                members.entry((occupier, occupied)).or_default().push(state as u32);
            }
        }
        let old = w.occupation.occupation_runtime.groups.as_deref().unwrap_or(&[]);
        let groups = members
            .into_iter()
            .map(|((occupier, occupied), members)| {
                let countries = CountryPair { occupier, occupied };
                let active = old.iter().find(|g| g.countries == countries).and_then(|g| g.active.clone());
                CoreOccupationGroup { countries, members, active }
            })
            .collect();
        w.occupation.occupation_runtime.groups = Some(groups);
        Ok(())
    }
}

pub mod exile {
    use crate::sim::politics_host::CORE_POLITICS_HOST;

    use crate::sim::{Bin, CountryId, KINDS, World};
    pub use aoww_sim_politics::exile::{EquipExileError, EscapingDivision, GeneratedLeader, ReinstateExileError};

    pub fn exile_host(w: &World, c: u16) -> Option<u16> {
        aoww_sim_politics::exile::exile_host(w, c)
    }

    pub fn legitimacy(w: &World, c: u16) -> f64 {
        aoww_sim_politics::exile::legitimacy(w, c)
    }

    pub(crate) fn become_exiled_in(w: &mut World, c: u16, host: u16, legitimacy: Option<f64>) -> bool {
        aoww_sim_politics::exile::become_exiled_in(w, c, host, legitimacy)
    }

    pub fn exile_capitulated(w: &World, c: u16) -> bool {
        aoww_sim_politics::exile::exile_capitulated(w, c)
    }

    pub fn exile_occupiers(w: &World) -> Vec<(u16, Vec<u16>)> {
        aoww_sim_politics::exile::exile_occupiers(w)
    }

    pub(crate) fn end_exile(w: &mut World, c: u16) -> bool {
        aoww_sim_politics::exile::end_exile(w, &CORE_POLITICS_HOST, c)
    }

    pub fn check_equip_exile(w: &World, host: u16, c: u16) -> Result<(), EquipExileError> {
        aoww_sim_politics::exile::check_equip_exile(w, &CORE_POLITICS_HOST, host, c)
    }

    pub fn check_reinstate_exile(w: &World, host: u16, c: u16) -> Result<(), ReinstateExileError> {
        aoww_sim_politics::exile::check_reinstate_exile(w, host, c)
    }

    pub(crate) fn add_legitimacy(w: &mut World, c: u16, amount: f64) -> bool {
        aoww_sim_politics::exile::add_legitimacy(w, c, amount)
    }

    pub(crate) fn gie_host_for(w: &World, c: u16, enemies: &[u16]) -> Option<u16> {
        aoww_sim_politics::exile::gie_host_for(w, c, enemies)
    }

    pub(crate) fn capitulate_into_exile(w: &mut World, c: u16, host: u16, enemies: &[u16], taken: &[u32], winner: u16) {
        aoww_sim_politics::exile::capitulate_into_exile(w, &CORE_POLITICS_HOST, c, host, enemies, taken, winner);
    }

    pub(crate) fn tick_exiles(w: &mut World) {
        aoww_sim_politics::exile::tick_exiles(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn is_exile_host(w: &World, host: u16) -> bool {
        aoww_sim_politics::exile::is_exile_host(w, host)
    }

    pub(crate) fn exile_starting_wing_experience(w: &World, owner: CountryId) -> u16 {
        aoww_sim_politics::exile::exile_starting_wing_experience(w, owner)
    }

    pub(crate) fn exile_deployment_training_cap(w: &World, owner: CountryId) -> u16 {
        aoww_sim_politics::exile::exile_deployment_training_cap(w, owner)
    }

    pub(crate) fn deployment_capital(w: &World, c: u16) -> Option<u32> {
        aoww_sim_politics::exile::deployment_capital(w, c)
    }

    pub(crate) fn gie_host_factories(w: &World) -> Vec<(i32, i32)> {
        aoww_sim_politics::exile::gie_host_factories(w)
    }

    pub(crate) fn gie_host_dockyards(w: &World) -> Vec<i32> {
        aoww_sim_politics::exile::gie_host_dockyards(w)
    }

    pub(crate) fn exile_war_score_legitimacy(w: &mut World, c: u16, score: f64) {
        aoww_sim_politics::exile::exile_war_score_legitimacy(w, c, score);
    }

    pub(crate) fn flies_from_host(w: &World, owner: CountryId, holder: CountryId) -> bool {
        aoww_sim_politics::exile::flies_from_host(w, owner, holder)
    }

    pub(crate) fn grant_exile_army_leader(w: &mut World, exile: u16, recipient: u16) -> u32 {
        aoww_sim_politics::exile::grant_exile_army_leader(w, exile, recipient)
    }

    pub(crate) fn exile_equipment_gap(w: &World, c: u16) -> [i64; KINDS] {
        aoww_sim_politics::exile::exile_equipment_gap(w, &CORE_POLITICS_HOST, c)
    }

    pub(crate) fn send_to_exile(w: &mut World, host: u16, c: u16, gap: [i64; KINDS], reserve: [i64; KINDS]) -> [i64; KINDS] {
        aoww_sim_politics::exile::send_to_exile(w, &CORE_POLITICS_HOST, host, c, gap, reserve)
    }

    pub(crate) fn state_generated_leaders(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::exile::state_generated_leaders(w, &CORE_POLITICS_HOST, b);
    }

    pub(crate) fn state_exiles(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::exile::state_exiles(w, b);
    }
}

pub mod occupation {
    #[cfg(any(test, feature = "test-support"))]
    use crate::sim::Static;
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Bin, CountryId, World};
    #[cfg(any(test, feature = "test-support"))]
    use std::rc::Rc;
    #[cfg(any(test, feature = "test-support"))]
    use std::sync::Arc;

    #[cfg(any(test, feature = "test-support"))]
    pub fn state_static_vp_cache(st: &Arc<Static>) -> Rc<aoww_sim_politics::occupation::StateStaticVpCache> {
        aoww_sim_politics::occupation::state_static_vp_cache(&CORE_POLITICS_HOST, st)
    }

    pub(crate) fn release_country_garrison(w: &mut World, owner: CountryId) -> Result<(), String> {
        aoww_sim_politics::occupation::release_country_garrison(w, owner)
    }

    pub fn tick_occupation(w: &mut World) {
        aoww_sim_politics::occupation::tick_occupation(w, &CORE_POLITICS_HOST);
    }

    pub(crate) fn damage_state_building(w: &mut World, i: usize, kind: usize, hundredths: u32) {
        aoww_sim_politics::occupation::damage_state_building(w, &CORE_POLITICS_HOST, i, kind, hundredths);
    }

    pub fn occupation_law_for(w: &World, occupier: u16, original: u16) -> u16 {
        aoww_sim_politics::occupation::occupation_law_for(w, occupier, original)
    }

    pub(crate) fn state_garrison_loss_settlement(w: &mut World, b: &mut Bin) {
        aoww_sim_politics::occupation::state_garrison_loss_settlement(w, b);
    }

    pub(crate) fn tick_resistance_activity(world: &mut World) {
        aoww_sim_politics::occupation::tick_resistance_activity(world, &CORE_POLITICS_HOST);
    }

    pub(crate) fn return_control(w: &mut World) {
        aoww_sim_politics::occupation::return_control(w, &CORE_POLITICS_HOST);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn spread_resistance(w: &mut World) {
        aoww_sim_politics::occupation::spread_resistance(w, &CORE_POLITICS_HOST);
    }
}

pub(crate) mod peace_contribution {
    use crate::sim::{World, peace};

    pub(crate) fn settle_peace_combat_credit(w: &mut World, credits: Vec<peace::PeaceCombatCredit>, losses: &[i32]) {
        aoww_sim_politics::peace_contribution::settle_peace_combat_credit(w, credits, losses);
    }
}

pub(crate) mod peace_equipment {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{Division, World, peace};
    use std::collections::BTreeMap;

    pub(crate) use aoww_sim_politics::peace_equipment::LandEquipmentHourLoss;

    pub(crate) fn land_equipment_value_at_strength(w: &World, d: &Division, strength: i32) -> Option<BTreeMap<(u8, u32), (i64, i64)>> {
        aoww_sim_politics::peace_equipment::land_equipment_value_at_strength(w, &CORE_POLITICS_HOST, d, strength)
    }

    pub(crate) fn settle_land_equipment_credit(w: &mut World, credits: &[peace::PeaceCombatCredit], losses: Vec<LandEquipmentHourLoss>) {
        aoww_sim_politics::peace_equipment::settle_land_equipment_credit(w, &CORE_POLITICS_HOST, credits, losses);
    }
}
