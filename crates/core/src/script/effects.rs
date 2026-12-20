//! Script effects, grouped by what they change. `World::effect` builds an
//! `EffectCtx` and routes each keyword to the group that handles it.

pub(crate) mod country_military;
mod country_military_forces;
pub(crate) mod diplomacy;
pub(crate) mod scopes_misc;
