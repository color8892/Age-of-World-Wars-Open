//! Read-only queries and snapshots over shared world state.
//! The application supplies cross-domain rules through explicit bindings.
#![forbid(unsafe_code)]
#![allow(
    clippy::needless_range_loop,
    clippy::inconsistent_digit_grouping,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::missing_const_for_thread_local
)]

pub mod query;
pub use aoww_query_model::{eval, map_colors, view};
mod bindings;
pub mod model;
pub use bindings::Bindings;
