//! National priorities use only the country's own forces, current resource
//! settlement and pressure on its capital. They are rebuilt after declarations
//! each day and carry no hidden state across a save.
use crate::AiHost;
use aoww_country::ai::{BuildingKind, FACTORY_POWER, Project, StateBuildSlot};
use aoww_types::{CountryId, ai_rules, cast, res};
use aoww_world::{World, types::Division};
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Outlook {
    /// Aggregate strength for public comparisons, including units in transit.
    pub strength: i64,
    /// Actual strength of ready formations still available on land.
    ready_strength: i64,
    pub fielded: u32,
    pub ready: u32,
    pub capital_threat: bool,
    pub strained: bool,
    pub short: [i32; res::N],
}

impl Outlook {
    pub fn recovering(self) -> bool {
        self.capital_threat || self.ready.saturating_mul(2) < self.fielded || self.strained
    }

    pub fn power(self, military: i64) -> i64 {
        self.strength.saturating_add(military.saturating_mul(FACTORY_POWER))
    }

    pub fn discretionary_power(self, total: i64) -> Option<i64> {
        if self.recovering() || self.fielded == 0 {
            return None;
        }
        // Only apply this estimate to the country's own proposed commitment.
        // A rival's local supply and organisation are private information.
        let industrial = total.saturating_sub(self.strength).max(0);
        let support = industrial.saturating_mul(i64::from(self.ready)) / i64::from(self.fielded);
        Some(self.ready_strength.saturating_add(support))
    }
}

pub(crate) fn ready(d: &Division) -> bool {
    d.strength >= 500 && d.org >= 500 && d.supply_lack < 500
}

pub(crate) fn in_transit(w: &World, host: &dyn aoww_ai_api::AiOperationsHost) -> BTreeSet<u32> {
    w.logistics
        .transit
        .sailings
        .iter()
        .map(|s| s.division)
        .chain(w.air.airborne_runtime.flights.iter().filter(|f| host.division_in_airborne_transit(w, f.division)).map(|f| f.division))
        .collect()
}

pub(crate) fn assess(w: &World, host: &dyn AiHost) -> Vec<Outlook> {
    let nc = w.st.n_countries;
    let away = in_transit(w, host);
    // A physical census and the readiness count share one division pass.
    // Partition by fixed record ranges, then combine in input order.
    let partial: Vec<_> = w
        .divisions
        .par_chunks(4096)
        .map(|chunk| {
            let mut rows = vec![(0i64, 0i64, 0u32, 0u32); nc];
            for d in chunk {
                let Some((power, ready_power, fielded, fit)) = rows.get_mut(d.owner.index()) else { continue };
                if d.strength <= 0 {
                    continue;
                }
                *power += i64::from(d.strength);
                if away.contains(&d.id) {
                    continue;
                }
                *fielded += 1;
                if ready(d) {
                    *fit += 1;
                    *ready_power += i64::from(d.strength);
                }
            }
            rows
        })
        .collect();
    let mut rows = vec![Outlook::default(); nc];
    for chunk in partial {
        for (row, (power, ready_power, fielded, fit)) in rows.iter_mut().zip(chunk) {
            row.ready_strength = row.ready_strength.saturating_add(ready_power);
            row.strength = row.strength.saturating_add(power);
            row.fielded = row.fielded.saturating_add(fielded);
            row.ready = row.ready.saturating_add(fit);
        }
    }
    let books = &w.commerce.trade;
    for (c, row) in rows.iter_mut().enumerate() {
        if w.alive.get(c) != Some(&true) {
            continue;
        }
        let owner = CountryId(cast::to_u16(c));
        row.capital_threat = w.capital.get(c).is_some_and(|cap| {
            w.controller.get(cap.index()) == Some(&owner) && w.combat.incoming.get(cap.index()).copied().unwrap_or(0) >= 50
        });
        let (Some(need), Some(local), Some(imports), Some(exports)) =
            (books.res_need.get(c), books.res_production.get(c), books.res_imported.get(c), books.res_exported.get(c))
        else {
            continue;
        };
        for (short, ((&need, &local), (&imports, &exports))) in
            row.short.iter_mut().zip(need.iter().zip(local).zip(imports.iter().zip(exports)))
        {
            let supplied = (i64::from(local) + i64::from(imports) - i64::from(exports)).max(0);
            *short = cast::to_i32((i64::from(need) - supplied).max(0));
        }
        let (assigned, loss) =
            w.production.production_lines.get(c).into_iter().flatten().filter(|l| l.factories > 0 && l.remaining != Some(0)).fold(
                (0u64, 0u64),
                |(assigned, loss), line| {
                    let n = u64::from(line.factories);
                    (assigned.saturating_add(n), loss.saturating_add(n * u64::from(line.penalty)))
                },
            );
        // Dormant lines and a recovering penalty cannot prolong a crisis.
        row.strained = assigned > 0
            && loss >= assigned.saturating_mul(250)
            && row.short.iter().zip(need).any(|(&n, &total)| n > 0 && n.saturating_mul(4) >= total);
    }
    rows
}

pub(crate) fn pause_new_front(w: &World, c: usize, outlook: Outlook) -> bool {
    w.st.ai_legacy.get(c).copied().unwrap_or(0) & ai_rules::ATTACK == 0 && outlook.recovering()
}

/// Select at most one project which actually increases retained material
/// output. A queued upgrade, repair or conflicting keystone keeps its place.
pub(crate) fn recovery_project(
    w: &World,
    host: &dyn aoww_ai_api::AiConstructionHost,
    c: CountryId,
    view: &Outlook,
    slots: &mut [StateBuildSlot],
    queue: &[Project],
) -> Option<Project> {
    use BuildingKind::{EnergyInfrastructure, IndustrialInfrastructure, Infrastructure, Refinery};
    if !view.short.iter().any(|&v| v > 0) || queue.iter().any(|p| matches!(p.kind, IndustrialInfrastructure | Infrastructure | Refinery)) {
        return None;
    }
    let mut best = None;
    for (slot_index, slot) in slots.iter().enumerate() {
        let s = slot.state as usize;
        if !slot.has_core || w.state_owner.get(s) != Some(&c) || aoww_types::CountryId(aoww_world::state_holder(w, s)) != c {
            continue;
        }
        let [infra, industrial] = host.resource_project_gains(w, c, s);
        let mut rubber = [0; res::N];
        rubber[res::RUBBER] = aoww_world::refinery_rubber_per_level(w, c.index());
        for (priority, (kind, gain)) in
            [(IndustrialInfrastructure, industrial), (Infrastructure, infra), (Refinery, rubber)].into_iter().enumerate()
        {
            if kind.takes_slot() && slot.free_slots <= 0 {
                continue;
            }
            if kind == IndustrialInfrastructure && queue.iter().any(|p| p.state == slot.state && p.kind == EnergyInfrastructure) {
                continue;
            }
            let mut useful = 0i64;
            for (&need, delta) in view.short.iter().zip(gain) {
                // Do not exchange one bottleneck for a new one.
                if delta < 0 {
                    useful = 0;
                    break;
                }
                useful += i64::from(delta.min(need));
            }
            if useful <= 0 || !host.building_dlc_allowed(w, c, kind) || host.queueable_levels(w, c, slot.state, 0, kind) <= 0 {
                continue;
            }
            let value = useful.saturating_mul(1_000_000) / kind.cost().max(1);
            let key = (value, Reverse(slot.state), Reverse(priority));
            if best.is_none_or(|(k, _, _)| key > k) {
                best = Some((key, slot_index, kind))
            }
        }
    }
    let (_, index, kind) = best?;
    let slot = slots.get_mut(index)?;
    if kind.takes_slot() {
        slot.free_slots -= 1
    }
    Some(Project { state: slot.state, kind, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::Outlook;
    #[test]
    fn only_ready_strength_can_support_a_new_commitment() {
        let mut view = Outlook { fielded: 10, ready: 5, ..Default::default() };
        assert_eq!(view.discretionary_power(4000), Some(2000));
        view.strength = 3500;
        view.ready_strength = 1000;
        assert_eq!(view.discretionary_power(4000), Some(1250));
        view.ready = 4;
        assert_eq!(view.discretionary_power(4000), None);
        view.ready = 10;
        view.capital_threat = true;
        assert!(view.recovering());
        view.capital_threat = false;
        view.strained = true;
        assert_eq!(view.discretionary_power(4000), None);
        assert_eq!(Outlook::default().discretionary_power(4000), None);
    }
}
