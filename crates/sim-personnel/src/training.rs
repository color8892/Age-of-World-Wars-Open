//! Daily training queue. Start entries in priority order, then deploy the completed
//! entries in that same order after restoring the surviving queue.
use crate::world_view::{ManpowerLedger, PersonnelMut, PersonnelRead};
use crate::{deployment::reserve_supply, recruitment::resolve_best_deploy_province_in};
use aoww_types::CountryId;
use aoww_world::{
    Static,
    helpers::state_holder_in,
    types::{DivisionKind, Training},
};

/// What the training queue needs from its caller. The queue itself only reads and changes the
/// personnel views that `views` borrows; `W` is opaque to it (Core passes the `World`). The other
/// three are the steps that still need more than those views: the deploy capital, a day of
/// training with its equipment draw (sim-economy) and placing the finished division.
pub struct TrainingHooks<W> {
    pub views: fn(&mut W) -> (PersonnelMut<'_>, PersonnelRead<'_>),
    pub capital: fn(&W, CountryId) -> Option<u32>,
    pub advance: fn(&mut W, &Static, CountryId, &mut Training) -> bool,
    pub deploy: fn(&mut W, CountryId, u32, DivisionKind, Training),
}

enum Funding {
    Started,
    Wait,
    Cancel,
}

fn fund_training(ledger: &mut ManpowerLedger, r: &PersonnelRead, owner: CountryId, t: &mut Training, mp: i64) -> Funding {
    let c = owner.index();
    // A colonial division: the subject pays its level's share of the manpower, for as
    // long as it is still the owner's subject at a level that allows it.
    let (from_subject, from_owner) = match t.colonial_from {
        None => (0, mp),
        Some(subject) => match aoww_world::helpers::subject_tier_in(&r.diplomacy.subjects, r.st, subject) {
            Some(tier)
                if r.diplomacy.subjects.overlord.get(subject as usize).copied().flatten() == Some(owner.raw())
                    && tier.manpower_share > 0.0 =>
            {
                // The overlord's `autonomy_manpower_share_from_subjects` scales the subject's share.
                let scale = 1.0 + r.country_mods.get(c).map_or(0.0, |m| f64::from(m.autonomy_manpower_share_from_subjects));
                let share = aoww_types::cast::f64_to_i64((mp as f64 * (tier.manpower_share * scale.max(0.0)).clamp(0.0, 1.0)).round());
                (share, mp - share)
            }
            _ => {
                return Funding::Cancel;
            }
        },
    };
    if ledger.available(c, t.veteran_manpower) < from_owner
        || t.colonial_from.is_some_and(|s| ledger.available(s as usize, false) < from_subject)
    {
        return Funding::Wait;
    }
    ledger.take(c, t.veteran_manpower, from_owner);
    if let Some(s) = t.colonial_from {
        ledger.take(s as usize, false, from_subject);
    }
    t.subject_manpower = from_subject;
    t.started = true;

    Funding::Started
}

enum QueueAction {
    Keep,
    Cancel,
    Deploy(DivisionKind),
}

/// Resolve scarce inputs in priority order, preserving original order for ties.
/// Compact the queue once, independently of completion order.
fn process_queue(queue: &mut Vec<Training>, mut advance: impl FnMut(&mut Training) -> QueueAction) -> Vec<(DivisionKind, Training)> {
    let mut order: Vec<_> = queue.iter().enumerate().map(|(i, t)| (std::cmp::Reverse(t.priority), i)).collect();
    order.sort_unstable();
    let mut deployed = Vec::new();
    let mut finished = vec![false; queue.len()];
    for (_, i) in order {
        let Some((entry, done)) = queue.get_mut(i).zip(finished.get_mut(i)) else { continue };
        match advance(entry) {
            QueueAction::Keep => continue,
            QueueAction::Cancel => {}
            QueueAction::Deploy(kind) => deployed.push((kind, std::mem::take(entry))),
        }
        *done = true;
    }
    let mut remove = finished.into_iter();
    queue.retain(|_| !remove.next().unwrap_or(false));
    deployed
}

pub fn train_queued_divisions<W>(
    w: &mut W,
    st: &Static,
    spare: &mut [i32],
    best_deploy: &mut [Option<Option<u32>>],
    hooks: &TrainingHooks<W>,
) {
    for c in 0..st.n_countries {
        if (hooks.views)(w).0.training.training.get(c).is_none_or(Vec::is_empty) {
            continue;
        }
        // An exile with enough legitimacy deploys at its host's capital.
        let owner = CountryId(aoww_types::cast::to_u16(c));
        let Some(cap) = (hooks.capital)(w, owner) else { continue };
        let Some(queue_slot) = (hooks.views)(w).0.training.training.get_mut(c) else { continue };
        let mut queue = std::mem::take(queue_slot);
        let deployed = process_queue(&mut queue, |t| {
            let (m, _) = (hooks.views)(w);
            let Some((kind, cost)) = m
                .training
                .templates
                .get(c)
                .and_then(|ts| ts.get(t.template_id as usize))
                .map(|tmpl| (tmpl.kind, (!t.started).then(|| tmpl.manpower_cost_from(&st.unit_data))))
            else {
                // Never discard paid manpower and equipment when a catalog
                // entry is temporarily unavailable. Keep it cancellable.
                return if t.started { QueueAction::Keep } else { QueueAction::Cancel };
            };
            if let Some(cost) = cost {
                let (mut m, r) = (hooks.views)(w);
                match fund_training(&mut m.manpower, &r, owner, t, cost) {
                    Funding::Cancel => return QueueAction::Cancel,
                    Funding::Wait => return QueueAction::Keep,
                    Funding::Started => {}
                }
            }
            if (hooks.advance)(w, st, owner, t) { QueueAction::Deploy(kind) } else { QueueAction::Keep }
        });
        if let Some(slot) = (hooks.views)(w).0.training.training.get_mut(c) {
            *slot = queue;
        }
        for (kind, entry) in deployed {
            let (_, r) = (hooks.views)(w);
            let preferred_state = entry.deploy_state;
            let preferred = if (preferred_state as usize) < r.st.states.len()
                && state_holder_in(r.st, r.controller, preferred_state as usize) == owner.raw()
            {
                r.st.states.get(preferred_state as usize).and_then(|state| {
                    state
                        .provinces
                        .iter()
                        .copied()
                        .filter(|&p| {
                            st.land.get(p as usize).copied().unwrap_or(false) && r.controller.get(p as usize).copied() == Some(owner)
                        })
                        .max_by_key(|&p| (spare.get(p as usize).copied().unwrap_or(0), std::cmp::Reverse(p)))
                })
            } else {
                None
            };
            let deploy_at = preferred.or_else(|| resolve_best_deploy_province_in(r.controller, st, spare, best_deploy, c)).unwrap_or(cap);
            reserve_supply(&r, owner, entry.template_id, deploy_at, spare, best_deploy);
            (hooks.deploy)(w, owner, deploy_at, kind, entry);
        }
    }
}

#[cfg(test)]
#[path = "training_tests.rs"]
mod tests;
