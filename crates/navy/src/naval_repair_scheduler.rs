//! Pure daily repair allocation over named ships and caller-supplied budgets.
//!
//! This module neither changes ships nor invents dockyard/HP conversion rules.
//! Ports are shared across owners; the caller explicitly identifies the country
//! funding each port. Unspecified ports retain owner-funded standalone behavior.
//! All inputs are validated before allocation and all output is stably ordered.
//! A successful plan is a preview, not authority to apply HP or spend resources.

use crate::naval_ship_runtime::ShipId;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairLocation {
    InPort,
    AtSea,
    Sunk,
}

/// The World adapter checks control, diplomatic access and port operability.
/// Unknown access is never treated as permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortAccess {
    Allowed,
    Denied,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepairCandidate {
    pub ship: ShipId,
    pub owner: u16,
    pub port: Option<u32>,
    pub hp: f32,
    pub hp_max: f32,
    pub location: RepairLocation,
    pub access: PortAccess,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountryBudget {
    pub owner: u16,
    /// Live operating dockyards, including offsite sources, before repairs.
    pub available_dockyards: u32,
    /// Policy ceiling, clamped to live availability after territory changes.
    pub repair_limit: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortBudget {
    pub port: u32,
    /// One physical port pool, shared by every country using that port.
    pub available_slots: u32,
}

/// Explicit caller rules; deliberately no Default/vanilla claim.
/// Work is an indivisible daily quantum. A ship finishing early still consumes
/// one quantum; unused sub-day capacity is not reassigned by this daily model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScheduleRules {
    pub dockyards_per_ship: u32,
    pub port_slots_per_ship: u32,
    /// Fraction of maximum HP restored by one work quantum, in (0, 1].
    pub daily_hp_fraction: f32,
}

#[derive(Debug, Clone, Default)]
pub struct RepairPolicy {
    /// Explicit port priority: 0 low, 1 medium, 2 high (internal encoding).
    pub port_priorities: BTreeMap<u32, u8>,
    /// Live country repair speed, already composed by the World adapter.
    pub daily_hp_fractions: BTreeMap<u16, f32>,
    /// Port controller supplies the dockyards, including repairs of allied ships.
    /// Empty means owner-funded, for callers without a political port model.
    pub dockyard_owners: BTreeMap<u32, u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RuleField {
    DockyardsPerShip,
    PortSlotsPerShip,
    DailyHpFraction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HpField {
    Maximum,
    Current,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum InputError {
    InvalidRule(RuleField),
    DuplicateCountry(u16),
    DuplicatePort(u32),
    DuplicateCandidate(ShipId),
    InvalidShipId,
    UnknownCountry { ship: ShipId, owner: u16 },
    UnknownPort { ship: ShipId, port: u32 },
    InvalidHp { ship: ShipId, field: HpField },
    InconsistentSunkState(ShipId),
    InvalidPortPriority(u32),
    InvalidCountryRepairRate(u16),
    InvalidPortDockyardOwner { port: u32, owner: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitReason {
    Sunk,
    AtSea,
    Undamaged,
    NoPort,
    PortUnavailable,
    PortUnknown,
    CountryDockyardLimit,
    PortSlotLimit,
    NoRepresentableProgress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingShip {
    pub ship: ShipId,
    pub reason: WaitReason,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepairAssignment {
    pub ship: ShipId,
    pub owner: u16,
    /// The country charged; ship ownership remains `owner`.
    pub budget_owner: u16,
    pub port: u32,
    /// Preconditions for the eventual atomic World commit.
    pub hp_before: f32,
    pub hp_max: f32,
    pub hp_after: f32,
    pub hp_repaired: f32,
    pub dockyards_used: u32,
    pub slots_used: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountryAllocation {
    pub owner: u16,
    pub available_dockyards: u32,
    pub repair_ceiling: u32,
    pub repair_used: u32,
    /// Only this remainder may be passed to naval production.
    pub production_available: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortAllocation {
    pub port: u32,
    pub available_slots: u32,
    pub used_slots: u32,
    pub remaining_slots: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepairSchedule {
    pub day: u32,
    pub assignments: Vec<RepairAssignment>,
    pub waiting: Vec<WaitingShip>,
    pub countries: Vec<CountryAllocation>,
    pub ports: Vec<PortAllocation>,
}

/// Allocate a single day's snapshot in ascending ShipId order, regardless of
/// owner or input order. Invalid snapshots return all distinct errors and no
/// partial schedule. ShipId priority is an explicit engineering policy, not
/// vanilla priority/fairness. Country exhaustion takes precedence over port
/// exhaustion when both constrain the same otherwise eligible ship.
#[cfg(test)]
pub fn schedule_repairs(
    day: u32,
    candidates: &[RepairCandidate],
    countries: &[CountryBudget],
    ports: &[PortBudget],
    rules: ScheduleRules,
) -> Result<RepairSchedule, Vec<InputError>> {
    schedule_repairs_with_policy(day, candidates, countries, ports, rules, &RepairPolicy::default())
}

/// Ports with higher explicit priority obtain the national dockyard budget
/// first, as the original NAVY_DOCKYARD_REPAIR_POLICY_INFO explains. Equal
/// priorities retain stable ShipId order; that tie-break is an engine policy.
pub fn schedule_repairs_with_policy(
    day: u32,
    candidates: &[RepairCandidate],
    countries: &[CountryBudget],
    ports: &[PortBudget],
    rules: ScheduleRules,
    policy: &RepairPolicy,
) -> Result<RepairSchedule, Vec<InputError>> {
    let mut errors = BTreeSet::new();
    if rules.dockyards_per_ship == 0 {
        errors.insert(InputError::InvalidRule(RuleField::DockyardsPerShip));
    }
    if rules.port_slots_per_ship == 0 {
        errors.insert(InputError::InvalidRule(RuleField::PortSlotsPerShip));
    }
    if !rules.daily_hp_fraction.is_finite() || rules.daily_hp_fraction <= 0.0 || rules.daily_hp_fraction > 1.0 {
        errors.insert(InputError::InvalidRule(RuleField::DailyHpFraction));
    }
    let mut country_map = BTreeMap::new();
    for country in countries {
        if country_map.insert(country.owner, *country).is_some() {
            errors.insert(InputError::DuplicateCountry(country.owner));
        }
    }
    let mut port_map = BTreeMap::new();
    for port in ports {
        if port_map.insert(port.port, *port).is_some() {
            errors.insert(InputError::DuplicatePort(port.port));
        }
    }
    let mut ordered = BTreeMap::new();
    for candidate in candidates {
        if ordered.insert(candidate.ship, *candidate).is_some() {
            errors.insert(InputError::DuplicateCandidate(candidate.ship));
        }
        if candidate.ship.0 == 0 {
            errors.insert(InputError::InvalidShipId);
        }
        if !country_map.contains_key(&candidate.owner) {
            errors.insert(InputError::UnknownCountry { ship: candidate.ship, owner: candidate.owner });
        }
        if let Some(port) = candidate.port
            && !port_map.contains_key(&port)
        {
            errors.insert(InputError::UnknownPort { ship: candidate.ship, port });
        }
        if !candidate.hp_max.is_finite() || candidate.hp_max <= 0.0 {
            errors.insert(InputError::InvalidHp { ship: candidate.ship, field: HpField::Maximum });
        }
        if !candidate.hp.is_finite() || candidate.hp < 0.0 || candidate.hp > candidate.hp_max {
            errors.insert(InputError::InvalidHp { ship: candidate.ship, field: HpField::Current });
        }
        if (candidate.location == RepairLocation::Sunk) != (candidate.hp == 0.0) {
            errors.insert(InputError::InconsistentSunkState(candidate.ship));
        }
    }
    for (&port, &priority) in &policy.port_priorities {
        if priority > 2 || !port_map.contains_key(&port) {
            errors.insert(InputError::InvalidPortPriority(port));
        }
    }
    for (&owner, &rate) in &policy.daily_hp_fractions {
        if !country_map.contains_key(&owner) || !rate.is_finite() || !(0.0..=1.0).contains(&rate) {
            errors.insert(InputError::InvalidCountryRepairRate(owner));
        }
    }
    for (&port, &owner) in &policy.dockyard_owners {
        if !port_map.contains_key(&port) || !country_map.contains_key(&owner) {
            errors.insert(InputError::InvalidPortDockyardOwner { port, owner });
        }
    }
    if !errors.is_empty() {
        return Err(errors.into_iter().collect());
    }

    let mut country_used = BTreeMap::<u16, u32>::new();
    let mut port_used = BTreeMap::<u32, u32>::new();
    let mut assignments = Vec::new();
    let mut waiting = Vec::new();
    let mut ordered: Vec<_> = ordered.values().collect();
    ordered.sort_by_key(|candidate| {
        (std::cmp::Reverse(candidate.port.and_then(|port| policy.port_priorities.get(&port).copied()).unwrap_or(1)), candidate.ship)
    });
    for candidate in ordered {
        let budget_owner = candidate.port.and_then(|port| policy.dockyard_owners.get(&port).copied()).unwrap_or(candidate.owner);
        // Validation above guarantees every budget owner is a known country.
        let Some(country) = country_map.get(&budget_owner) else {
            continue;
        };
        let used = country_used.get(&budget_owner).copied().unwrap_or(0);
        let remaining = country.available_dockyards.min(country.repair_limit) - used;
        let reason = match candidate.location {
            RepairLocation::Sunk => Some(WaitReason::Sunk),
            RepairLocation::AtSea => Some(WaitReason::AtSea),
            RepairLocation::InPort if candidate.hp == candidate.hp_max => Some(WaitReason::Undamaged),
            RepairLocation::InPort => match (candidate.port, candidate.access) {
                (None, _) => Some(WaitReason::NoPort),
                (_, PortAccess::Denied) => Some(WaitReason::PortUnavailable),
                (_, PortAccess::Unknown) => Some(WaitReason::PortUnknown),
                (Some(_), PortAccess::Allowed) if remaining < rules.dockyards_per_ship => Some(WaitReason::CountryDockyardLimit),
                (Some(port), PortAccess::Allowed)
                    if port_map.get(&port).is_none_or(|slots| {
                        slots.available_slots - port_used.get(&port).copied().unwrap_or(0) < rules.port_slots_per_ship
                    }) =>
                {
                    Some(WaitReason::PortSlotLimit)
                }
                _ => None,
            },
        };
        if let Some(reason) = reason {
            waiting.push(WaitingShip { ship: candidate.ship, reason });
            continue;
        }
        // min() bounds the result even if the finite operands' sum overflows.
        let hp_after = (candidate.hp
            + candidate.hp_max * policy.daily_hp_fractions.get(&candidate.owner).copied().unwrap_or(rules.daily_hp_fraction))
        .min(candidate.hp_max);
        let hp_repaired = hp_after - candidate.hp;
        if hp_repaired <= 0.0 {
            waiting.push(WaitingShip { ship: candidate.ship, reason: WaitReason::NoRepresentableProgress });
            continue;
        }
        let Some(port) = candidate.port else {
            continue;
        };
        *country_used.entry(budget_owner).or_default() += rules.dockyards_per_ship;
        *port_used.entry(port).or_default() += rules.port_slots_per_ship;
        assignments.push(RepairAssignment {
            ship: candidate.ship,
            owner: candidate.owner,
            budget_owner,
            port,
            hp_before: candidate.hp,
            hp_max: candidate.hp_max,
            hp_after,
            hp_repaired,
            dockyards_used: rules.dockyards_per_ship,
            slots_used: rules.port_slots_per_ship,
        });
    }
    Ok(RepairSchedule {
        day,
        assignments,
        waiting,
        countries: country_map
            .values()
            .map(|country| {
                let used = country_used.get(&country.owner).copied().unwrap_or(0);
                CountryAllocation {
                    owner: country.owner,
                    available_dockyards: country.available_dockyards,
                    repair_ceiling: country.available_dockyards.min(country.repair_limit),
                    repair_used: used,
                    production_available: country.available_dockyards - used,
                }
            })
            .collect(),
        ports: port_map
            .values()
            .map(|port| {
                let used = port_used.get(&port.port).copied().unwrap_or(0);
                PortAllocation {
                    port: port.port,
                    available_slots: port.available_slots,
                    used_slots: used,
                    remaining_slots: port.available_slots - used,
                }
            })
            .collect(),
    })
}

#[cfg(test)]
#[path = "naval_repair_scheduler_unit_tests.rs"]
mod tests;
