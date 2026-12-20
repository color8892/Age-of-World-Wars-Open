//! Simulation rules evaluated by Core independently of query and UI code.
#![forbid(unsafe_code)]

pub mod country_modifiers;
pub mod recruitment;

pub mod regional;

pub mod reinforcement;

pub mod initialization;

pub mod start_tables;

pub mod deployment;

pub mod training;

pub mod starting_armies;

pub mod world_view;
