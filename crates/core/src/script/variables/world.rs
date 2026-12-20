use super::{IsolatedEvaluation, World, global_name, store_temp, store_temp_mio, temp};
use crate::pdx::{Script, ScriptValue};
use crate::script::isolated_scope_frame;
use crate::script::note_reward_failure;
use crate::script::peace_context::resolve_peace_scope;
use crate::script::raids::raid_variable;
use crate::script::raids::script_unit;
use crate::script::resolve_isolated_scope;
use crate::script::script_mio_ref;
use crate::script::state_scope_trigger;
use crate::script::tag_index;
use crate::script::variables::raw_variables::native_country_operand;
use crate::script::variables::raw_variables::native_country_variable_updates;
use crate::script::{
    EffectCtx, IsolatedCountries, OFFSITE_CIV, OFFSITE_MIL, Scope, audit_unsupported, captured_army_leaders, navy_leaders,
};
use crate::sim::CountryId;
use crate::sim::direct_state_modifiers::direct_state_key_supported;
use crate::sim::leaders::leader_level;
use crate::sim::opinion_modifiers::diplomatic_opinion_milli;
use crate::sim::state_recruitment::add_direct_state_recruitment;
use crate::sim::supply::refresh_nuclear_supply;
use crate::sim::truck_wear::truck_wear_state_sources_checked;
use crate::sim::world_recruitment::num_equipment_in_armies_k;
#[path = "world/state_modifiers.rs"]
mod state_modifiers;
pub(crate) use state_modifiers::*;
#[path = "world/operands.rs"]
mod operands;
pub(in crate::script) use operands::*;
#[path = "world/updates.rs"]
mod updates;
pub(in crate::script) use updates::*;
/// Index standing for "the `global.` store" in a variable update.
pub(in crate::script) const GLOBAL_VARS: u16 = u16::MAX;

pub(crate) fn state_country_arrays(w: &mut World, b: &mut crate::save::Bin) {
    b.vec_len(&mut w.script_vars.country_arrays, w.st.n_countries);
    if w.script_vars.country_arrays.len() != w.st.n_countries
        || w.script_vars
            .country_arrays
            .iter()
            .flatten()
            .any(|(name, values)| !crate::script::mio_and_arrays::valid_array_name(name) || values.iter().any(String::is_empty))
    {
        b.fail("invalid country arrays");
    }
}

/// The `global.` variables.
pub(crate) fn state_global_variables(w: &mut World, b: &mut crate::save::Bin) {
    b.item(&mut w.script_vars.global_vars);
    b.item(&mut w.script_vars.global_arrays);
    if w.script_vars
        .global_arrays
        .iter()
        .any(|(name, values)| !crate::script::mio_and_arrays::valid_array_name(name) || values.iter().any(String::is_empty))
    {
        b.fail("invalid global arrays");
    }
    if w.script_vars.global_vars.iter().any(|(k, v)| k.is_empty() || !v.is_finite()) {
        b.fail("invalid global variables");
    }
}
