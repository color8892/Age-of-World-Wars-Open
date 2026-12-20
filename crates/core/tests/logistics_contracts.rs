//! Synthetic logistics scenarios with the same host as the game.

#[path = "logistics_contracts/armor_allocation.rs"]
mod armor_allocation;

#[path = "logistics_contracts/sea_refuel.rs"]
mod sea_refuel;

#[path = "logistics_contracts/composed_designs.rs"]
mod composed_designs;

#[path = "logistics_contracts/unit_fuel_tests.rs"]
mod unit_fuel_tests;

#[path = "logistics_contracts/hourly_supply_tests.rs"]
mod hourly_supply_tests;
