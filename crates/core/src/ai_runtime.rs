//! Desktop builds inject the planner once. Standalone Core and tests use the linked planner.
use crate::sim::{CountryId, World};
use aoww_ai_api::AiRuntime;
use aoww_world::Bin;

#[cfg(not(any(test, feature = "builtin-ai")))]
static PLANNER: std::sync::OnceLock<&'static AiRuntime> = std::sync::OnceLock::new();

/// Install once before creating worlds in a build without builtin-ai.
/// A conflicting registration never replaces an active planner.
pub fn install_ai(planner: &'static AiRuntime) -> Result<(), &'static str> {
    #[cfg(any(test, feature = "builtin-ai"))]
    let installed = &aoww_sim_ai::RUNTIME;
    #[cfg(not(any(test, feature = "builtin-ai")))]
    let installed = *PLANNER.get_or_init(|| planner);
    if std::ptr::eq(installed, planner) { Ok(()) } else { Err("cannot replace the running AI planner") }
}

pub(crate) fn try_runtime() -> Result<&'static AiRuntime, &'static str> {
    #[cfg(any(test, feature = "builtin-ai"))]
    {
        Ok(&aoww_sim_ai::RUNTIME)
    }
    #[cfg(not(any(test, feature = "builtin-ai")))]
    {
        PLANNER.get().copied().ok_or("install the AI planner before using Core")
    }
}

/// Non-fallible previews are unavailable until installation. Simulation,
/// commands and persistence check readiness before they can commit changes.
pub fn ai_ready() -> Result<(), &'static str> {
    try_runtime().map(|_| ())
}

pub fn justify_days(w: &World, owner: CountryId, target: u16) -> u32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return u32::MAX };
    (ai.justify_days)(w, owner, target)
}
pub fn ai_calls_ally(w: &World, caller: u16, ally: u16) -> bool {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.ai_calls_ally)(w, caller, ally)
}
pub fn guarantee_join_tension(w: &World, g: u16) -> i32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.guarantee_join_tension)(w, g)
}
pub fn declare_war_tension(w: &World, defender: CountryId, base: i32) -> i32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.declare_war_tension)(w, defender, base)
}
pub fn justify_tension(w: &World, owner: CountryId, target: u16, base: i32) -> i32 {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return Default::default() };
    (ai.justify_tension)(w, owner, target, base)
}
pub fn set_guarantee(w: &mut World, owner: CountryId, target: u16, enabled: bool) {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
    (ai.set_guarantee)(w, owner, target, enabled)
}
pub fn prune_ai_airborne(w: &mut World) {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
    (ai.prune_ai_airborne)(w)
}
pub fn player_managed(w: &World, c: usize) -> bool {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return true };
    (ai.player_managed)(w, c)
}
pub fn prune_ai_naval_staging(w: &mut World) {
    let Ok(ai) = crate::ai_runtime::try_runtime() else { return };
    (ai.prune_ai_naval_staging)(w)
}
pub fn state_ai_naval_staging(w: &mut World, b: &mut Bin) {
    let Ok(ai) = crate::ai_runtime::try_runtime() else {
        b.fail("AI planner unavailable");
        return;
    };
    (ai.state_ai_naval_staging)(w, b)
}
