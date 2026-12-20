pub(crate) mod ai_build {
    #[cfg(feature = "test-support")]
    use crate::country_ai::Project;
    #[cfg(feature = "test-support")]
    use crate::sim::World;
    #[cfg(feature = "test-support")]
    use crate::sim::ai_host::CORE_AI_HOST;

    #[cfg(feature = "test-support")]
    pub fn ai_fort_project(w: &World, c: u16, at_war: bool, queue: &[Project]) -> Option<Project> {
        aoww_sim_ai::ai_build::ai_fort_project(w, &CORE_AI_HOST, c, at_war, queue)
    }

    #[cfg(feature = "test-support")]
    pub fn ai_fort_heap(
        w: &World,
        c: u16,
        at_war: bool,
        queue: &[Project],
        land_provinces: &[u32],
    ) -> std::collections::BinaryHeap<std::cmp::Reverse<((i32, i32, u32), i32)>> {
        aoww_sim_ai::ai_build::ai_fort_heap(w, &CORE_AI_HOST, c, at_war, queue, land_provinces)
    }

    #[cfg(feature = "test-support")]
    pub fn ai_infrastructure_project(w: &World, c: u16, queue: &[Project]) -> Option<Project> {
        aoww_sim_ai::ai_build::ai_infrastructure_project(w, &CORE_AI_HOST, c, queue)
    }

    #[cfg(feature = "test-support")]
    pub fn ai_infrastructure_project_in(w: &World, c: u16, states: &[u32], queue: &[Project]) -> Option<Project> {
        aoww_sim_ai::ai_build::ai_infrastructure_project_in(w, &CORE_AI_HOST, c, states, queue)
    }
}

pub(crate) mod ai_airborne {
    pub use crate::ai_runtime::prune_ai_airborne;
    use crate::sim::World;
    use crate::sim::ai_host::CORE_AI_HOST;

    pub(in crate::sim) fn state_ai_airborne(w: &mut World, b: &mut crate::sim::Bin) {
        let Ok(ai) = crate::ai_runtime::try_runtime() else {
            b.fail("AI planner unavailable");
            return;
        };
        (ai.state_ai_airborne)(w, &CORE_AI_HOST, b);
    }
}

pub(crate) mod ai_naval {
    pub use crate::ai_runtime::{player_managed, prune_ai_naval_staging, state_ai_naval_staging};
    #[cfg(feature = "test-support")]
    use crate::sim::BTreeSet;
    #[cfg(feature = "test-support")]
    use crate::sim::World;
    #[cfg(feature = "test-support")]
    use crate::sim::ai_host::CORE_AI_HOST;

    #[cfg(feature = "test-support")]
    pub fn ai_naval_fixture_port(w: &World, c: u16) -> Option<u32> {
        aoww_sim_ai::ai_naval::ai_naval_fixture_port(w, &CORE_AI_HOST, c)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn ai_naval_division_free(w: &World, c: u16, d: &crate::sim::Division, home: &[bool]) -> bool {
        aoww_sim_ai::ai_naval::ai_naval_division_free(w, &CORE_AI_HOST, c, d, home)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn ai_naval_objective_with_funding(
        w: &World,
        c: u16,
        home: &[bool],
        cap: usize,
        funded: &BTreeSet<(u16, u32)>,
    ) -> Option<aoww_sim_ai::ai_naval::Objective> {
        aoww_sim_ai::ai_naval::ai_naval_objective_with_funding(w, &CORE_AI_HOST, c, home, cap, funded)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn ai_allied_theatre_shortfall(
        w: &World,
        c: u16,
        holder: crate::sim::CountryId,
        port: u32,
        at_sea: &BTreeSet<u32>,
    ) -> usize {
        aoww_sim_ai::ai_naval::ai_allied_theatre_shortfall(w, &CORE_AI_HOST, c, holder, port, at_sea)
    }
}
