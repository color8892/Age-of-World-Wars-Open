//! Resolve script operands against the current simulation world.
use super::World;
pub use aoww_script_ops::evaluation::IsolatedEvaluation;
#[cfg(feature = "test-support")]
pub use aoww_script_ops::evaluation::with_borrowed_frames;
pub(super) use aoww_script_ops::evaluation::{
    edit_temp_array, evaluation_frames_empty, global_name, store_temp, store_temp_mio, take_loop_iteration, temp, temp_array, temp_mio,
};
pub(super) use aoww_script_ops::{ArrayEdit, bind_script, edit_array};
#[path = "raw_variables.rs"]
pub(crate) mod raw_variables;
#[path = "variables/world.rs"]
pub(crate) mod world;
pub(super) use world::GLOBAL_VARS;

/// Coerce callers to the underlying World before comparing frame identities.
pub type Evaluation = aoww_script_ops::evaluation::Evaluation<World>;
