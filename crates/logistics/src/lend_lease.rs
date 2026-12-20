//! Lend-lease agreements: the lines (category or design, amount, share of
//! production, recurrence, pending units) and the agreement's delivery
//! clocks and production counters, with their save encoding. Core accrues,
//! dispatches and ships the cargo.

use aoww_save::{Bin, Saveable};

/// The `kind` of a fuel line (fuel is not an `EquipmentType`).
pub const LEND_LEASE_FUEL: u8 = 255;

/// One line of a lend-lease: `amount` units of `kind` (an `EquipmentType` index, or
/// `LEND_LEASE_FUEL`) each delivery, or once when `monthly` is false. With `percent`, `amount` is
/// the thousandths of what the sender made of that equipment since the last delivery. Daily
/// lines retain fractional units; `monthly` means recurring, including daily lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LendLeaseLine {
    pub kind: u8,
    pub amount: u32,
    pub monthly: bool,
    pub percent: bool,
    /// Daily instead of the normal delivery period; requires a recurring line.
    pub daily: bool,
    /// Fractional daily production-share units, in thousandths (v134).
    pub remainder: u16,
    /// Stable physical equipment design; 0 selects any model of this category (v139).
    pub model: u32,
    /// Accrued units awaiting dispatch; scarcity or missing convoys never erase them (v139).
    pub pending: u64,
    /// A single shipment has accrued its initial amount, and must not accrue it again.
    pub once_accrued: bool,
}

impl Saveable for LendLeaseLine {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.kind);
        b.num(&mut self.amount);
        b.boolean(&mut self.monthly);
        b.boolean(&mut self.percent);
        b.boolean(&mut self.daily);
        b.num(&mut self.remainder);
        b.num(&mut self.model);
        b.num(&mut self.pending);
        b.boolean(&mut self.once_accrued);
    }
}

/// A lend-lease from `sender` to `receiver` (v129; production counts v131).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LendLease {
    pub sender: u16,
    pub receiver: u16,
    pub lines: Vec<LendLeaseLine>,
    /// The day it started and the day of the next delivery.
    pub since: u32,
    pub next_delivery: u32,
    /// Units delivered since `since`, by kind (sorted; fuel under `LEND_LEASE_FUEL`).
    pub delivered: Vec<(u8, u64)>,
    /// What the sender made of each production-share line's kind since the last delivery.
    pub produced: Vec<(u8, u64)>,
    /// Production for daily-share lines only, cleared after each daily dispatch.
    pub daily_produced: Vec<(u8, u64)>,
    /// Prevent a second daily dispatch during the same simulation day.
    pub last_daily_delivery: u32,
    /// Production counted for specific design lines, separate from category totals (v139).
    pub produced_models: Vec<(u32, u64)>,
    pub daily_produced_models: Vec<(u32, u64)>,
}

impl Saveable for LendLease {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.sender);
        b.num(&mut self.receiver);
        b.vec(&mut self.lines);
        b.num(&mut self.since);
        b.num(&mut self.next_delivery);
        b.vec(&mut self.delivered);
        b.vec(&mut self.produced);
        b.vec(&mut self.daily_produced);
        b.num(&mut self.last_daily_delivery);
        b.vec(&mut self.produced_models);
        b.vec(&mut self.daily_produced_models);
    }
}

/// Maps an equipment kind to the convoy archetype key whose `lend_lease_cost` it uses.
pub fn convoy_archetype(kind: crate::equipment_types::EquipmentType) -> &'static str {
    use crate::equipment_types::EquipmentType;
    match kind {
        EquipmentType::InfantryWeapons => "infantry_equipment",
        EquipmentType::SupportEquipment => "support_equipment",
        EquipmentType::Artillery => "artillery_equipment",
        EquipmentType::Tanks => "medium_tank_chassis",
        EquipmentType::Motorized => "motorized_equipment",
        EquipmentType::AntiTank => "anti_tank_equipment",
        EquipmentType::AntiAir => "anti_air_equipment",
        EquipmentType::RocketArtillery => "rocket_artillery_equipment",
        EquipmentType::Mechanized => "mechanized_equipment",
        EquipmentType::ArmoredCar => "armored_car_equipment",
        EquipmentType::ArmoredSupportVehicle => "armored_support_vehicle",
        EquipmentType::Helicopter => "helicopter_equipment",
        EquipmentType::LandCruiser => "land_cruiser_chassis",
        EquipmentType::Motorbike => "motorbike_equipment",
        EquipmentType::SelfPropelledSuperHeavyArtillery => "self_propelled_super_heavy_artillery_equipment",
        EquipmentType::SuperHeavyArtillery => "super_heavy_artillery_equipment",
        EquipmentType::RailwayGun => "railway_gun_equipment",
        EquipmentType::Fighter | EquipmentType::Cas => "small_plane_airframe",
        EquipmentType::Scout => "medium_plane_airframe",
        EquipmentType::Bomber | EquipmentType::Transport | EquipmentType::Train => "large_plane_airframe",
        EquipmentType::GuidedMissile => "guided_missile_equipment",
        EquipmentType::BallisticMissile => "ballistic_missile_equipment",
        EquipmentType::NuclearMissile => "nuclear_missile_equipment",
        EquipmentType::SamMissile => "sam_missile_equipment",
    }
}

/// Validates structural invariants of a `LendLeaseLine`.
pub fn valid_lend_lease_line(l: &LendLeaseLine, is_lend_lease_kind: bool, is_missile_kind: bool) -> bool {
    l.amount > 0
        && (is_lend_lease_kind || (l.kind == LEND_LEASE_FUEL && !l.percent))
        && (!l.percent || l.amount <= 1000)
        && (!l.daily || l.monthly)
        && l.remainder < 1000
        && (l.remainder == 0 || (l.daily && l.percent))
        && (!l.once_accrued || (!l.monthly && l.pending > 0))
        && (l.model == 0 || l.kind != LEND_LEASE_FUEL)
        && (!is_missile_kind || l.model > 0)
}

#[cfg(test)]
#[path = "lend_lease_unit_tests.rs"]
mod tests;
