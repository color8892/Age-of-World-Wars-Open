//! Construct initial simulation state without loading files or executing scripts.
#![forbid(unsafe_code)]

pub mod country;
pub mod geography;
pub mod military;

#[cfg(test)]
#[path = "seed_tests.rs"]
mod seed_tests;
