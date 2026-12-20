//! Actual hourly destroyed holdings, apportioned only to the opponents that dealt damage.
use crate::PoliticsHost;
use crate::exile::{exile_host, exile_war_score_legitimacy};
use crate::peace::{self, record_war_contribution};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_world::types::Division;
use aoww_world::{FULL, KINDS, World};
use std::collections::BTreeMap;

pub use aoww_world::state::peace::LandEquipmentHourLoss;

pub fn land_equipment_value_at_strength(
    w: &World,
    host: &dyn PoliticsHost,
    d: &Division,
    strength: i32,
) -> Option<BTreeMap<(u8, u32), (i64, i64)>> {
    let mut at = *d;
    at.strength = strength.clamp(0, FULL);
    let held = host.division_equipment_held(w, &at);
    let mut named = [0i64; KINDS];
    let mut out = BTreeMap::new();
    if let Some(assigned) = w.equipment.named_inventory.divisions.get(&d.id) {
        for (&model, &count) in &assigned.lots.0 {
            let design = aoww_world::shared_reads::equipment_design_any(w, model)?;
            let (kind, ic) = (design.kind?.stock_slot()?, design.effective_ic_cost());
            let count = aoww_types::cast::to_i64(
                count as i128 * at.strength.clamp(0, assigned.strength.max(0)) as i128 / assigned.strength.max(1) as i128,
            );
            if let Some(slot) = named.get_mut(kind) {
                *slot = slot.saturating_add(count);
            }
            out.insert((aoww_types::cast::to_u8(kind), model), (count, ic));
        }
    }
    for (kind, typ) in EquipmentType::LAND.iter().enumerate() {
        // Anonymous holdings have no historic model identity. Value them by
        // the canonical category IC used by that engine stock ledger;
        // current research/MIO cannot retroactively change their value.
        // Unknown anonymous new-family models cannot earn a made-up destroyed IC value.
        if !typ.requires_native_land_model() {
            let held_k = held.get(kind).copied().unwrap_or(0);
            let named_k = named.get(kind).copied().unwrap_or(0);
            out.insert((aoww_types::cast::to_u8(kind), 0), ((held_k - named_k).max(0), typ.ic_cost()));
        }
    }
    Some(out)
}

pub fn settle_land_equipment_credit(
    w: &mut World,
    host: &dyn PoliticsHost,
    credits: &[peace::PeaceCombatCredit],
    mut losses: Vec<LandEquipmentHourLoss>,
) {
    let mut credits = credits.to_vec();
    credits.sort_by(|a, b| {
        (a.hour, a.victim, a.attacker, a.defender)
            .cmp(&(b.hour, b.victim, b.attacker, b.defender))
            .then_with(|| a.strength_fraction.total_cmp(&b.strength_fraction))
            .then_with(|| a.hp.total_cmp(&b.hp))
    });
    let mut shares = BTreeMap::<(u32, u32), BTreeMap<(u16, u16), f64>>::new();
    for credit in credits {
        if credit.strength_fraction.is_finite() && credit.strength_fraction > 0.0 && w.wars.at_war(credit.attacker, credit.defender) {
            *shares.entry((credit.hour, credit.victim)).or_default().entry((credit.attacker, credit.defender)).or_default() +=
                credit.strength_fraction;
        }
    }
    losses.sort_by_key(|r| (r.hour, r.victim, r.before, r.after));
    losses.dedup_by_key(|r| (r.hour, r.victim));
    let mut score_ic = BTreeMap::<(u16, u16), f64>::new();
    for loss in losses {
        if loss.before <= 0 || loss.before > FULL || loss.after < 0 || loss.after >= loss.before {
            continue;
        }
        let Some(d) = w.divisions.get(loss.victim as usize) else {
            continue;
        };
        let belligerent = host.volunteer_belligerent(w, d);
        let Some(opponents) = shares.get(&(loss.hour, loss.victim)) else {
            continue;
        };
        let total = opponents.iter().filter(|((_, enemy), _)| *enemy == belligerent).map(|(_, v)| *v).sum::<f64>();
        if !total.is_finite() || total <= 0.0 {
            continue;
        }
        let (Some(before), Some(after)) =
            (land_equipment_value_at_strength(w, host, d, loss.before), land_equipment_value_at_strength(w, host, d, loss.after))
        else {
            continue;
        };
        let destroyed_ic = before
            .iter()
            .map(|(key, &(count, cost))| {
                let remaining = after.get(key).map_or(0, |x| x.0);
                count.saturating_sub(remaining).max(0) as f64 * cost as f64 / 100.0
            })
            .sum::<f64>();
        if !destroyed_ic.is_finite() || destroyed_ic <= 0.0 {
            continue;
        }
        for (&pair, &fraction) in opponents {
            if pair.1 == belligerent {
                *score_ic.entry(pair).or_default() += destroyed_ic * (fraction / total);
            }
        }
    }
    for ((actor, enemy), ic) in score_ic {
        let score = record_war_contribution(w, actor, enemy, peace::WarContributionKind::LandEquipmentIc, ic);
        if score > 0.0 && exile_host(w, actor).is_some() {
            exile_war_score_legitimacy(w, actor, score);
        }
    }
}
