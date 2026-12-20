//! Monthly faction sharing uses a single pre-sharing snapshot of selected entities.
use super::{Bin, PoliticsHost, World, date_of, day_of, doctrine_progress};
use crate::faction_theaters::{faction_doctrine_sharing_enabled, faction_theater_commanders};
use aoww_data::doctrines::DoctrineReward;
use aoww_types::CountryId;
use std::collections::BTreeMap;

fn absolute_mastery(p: &doctrine_progress::DoctrineProgress, rewards: &[DoctrineReward]) -> u32 {
    rewards.iter().take(p.unlocked as usize).fold(p.mastery, |sum, r| sum.saturating_add(r.mastery))
}

#[cfg_attr(not(feature = "test-support"), allow(dead_code))]
pub fn sharing_grant(receiver: u32, donor: u32, cap: u32, budget: u32) -> u32 {
    donor.saturating_sub(receiver).min(cap.saturating_sub(receiver)).min(budget)
}

pub fn tick_faction_doctrine_sharing(w: &mut World, host: &dyn PoliticsHost) {
    let (year, month, day) = date_of(w.day);
    if day != 1 {
        return;
    }
    let month_start = day_of((year, month, 1));
    if w.diplomacy.factions.mastery_sharing_month.is_some_and(|d| d >= month_start) {
        return;
    }
    // owner, track, selected subdoctrine, faction, folder, absolute progress, cap.
    let mut snapshot = Vec::new();
    for (c, rows) in w.research.doctrines.doctrine_progress.iter().enumerate() {
        let Some(faction) = w.diplomacy.factions.leader.get(c).copied().flatten() else {
            continue;
        };
        for p in rows {
            let Some(grand) = w.st.doctrine_data.nodes.get(&p.grand) else {
                continue;
            };
            let Some(sub) = w.st.doctrine_data.nodes.get(&p.sub) else {
                continue;
            };
            if !faction_doctrine_sharing_enabled(w, CountryId(aoww_types::cast::to_u16(c)), &grand.folder)
                || w.research.doctrines.grand_doctrines.get(c).is_none_or(|g| !g.contains(&p.grand))
                || !grand.tracks.contains(&p.track)
                || !sub.supports_track(&p.track)
                || w.st
                    .doctrine_data
                    .tracks
                    .get(&p.track)
                    .and_then(|t| t.active.as_ref())
                    .is_some_and(|a| host.script_trigger(w, a, CountryId(aoww_types::cast::to_u16(c))) != Some(true))
                || sub.available.as_ref().is_some_and(|a| host.script_trigger(w, a, CountryId(aoww_types::cast::to_u16(c))) != Some(true))
            {
                continue;
            }
            let cap = sub.rewards.iter().fold(0u32, |sum, r| sum.saturating_add(r.mastery));
            if cap == 0 {
                continue;
            }
            snapshot.push((
                aoww_types::cast::to_u16(c),
                p.track.clone(),
                p.sub.clone(),
                faction,
                grand.folder.clone(),
                absolute_mastery(p, &sub.rewards).min(cap),
                cap,
            ));
        }
    }
    if snapshot.is_empty() {
        return;
    }
    w.diplomacy.factions.mastery_sharing_month = Some(month_start);
    let mut maxima = BTreeMap::<(u16, String, String, String), u32>::new();
    let mut budgets = BTreeMap::<u16, u32>::new();
    for (_, track, sub, faction, folder, current, _) in &snapshot {
        let max = maxima.entry((*faction, folder.clone(), track.clone(), sub.clone())).or_default();
        *max = (*max).max(*current);
        budgets.entry(*faction).or_insert_with(|| {
            let mut commanders = faction_theater_commanders(w, host, *faction);
            commanders.sort_unstable();
            commanders.dedup();
            let amount =
                w.st.defines.mastery_sharing_monthly as f64 + w.st.defines.mastery_sharing_per_commander as f64 * commanders.len() as f64;
            if !amount.is_finite() || amount <= 0.0 {
                0
            } else {
                aoww_types::cast::f64_to_u32((amount * 1000.0).floor().min(u32::MAX as f64))
            }
        });
    }
    let grants: Vec<_> = snapshot
        .into_iter()
        .filter_map(|(owner, track, sub, faction, folder, current, cap)| {
            let highest = *maxima.get(&(faction, folder, track.clone(), sub))?;
            let budget = *budgets.get(&faction)?;
            let grant = sharing_grant(current, highest, cap, budget);
            (grant > 0).then_some((owner, track, grant))
        })
        .collect();
    // Commit every receiver before reward scripts can alter another member's
    // selected doctrine or faction. Sharing cannot overflow into the bank.
    let data = w.st.doctrine_data.clone();
    let mut effects = Vec::new();
    let mut changed = Vec::new();
    for (owner, track, milli) in grants {
        let Some(p) =
            w.research.doctrines.doctrine_progress.get_mut(owner as usize).and_then(|rows| rows.iter_mut().find(|p| p.track == track))
        else {
            continue;
        };
        let Some(sub) = data.nodes.get(&p.sub) else {
            continue;
        };
        p.mastery = p.mastery.saturating_add(milli);
        while let Some(reward) = sub.rewards.get(p.unlocked as usize) {
            if p.mastery < reward.mastery {
                break;
            }
            p.mastery -= reward.mastery;
            p.unlocked += 1;
            if let Some(effect) = &reward.effect {
                effects.push((owner, effect.clone()));
            }
        }
        if p.unlocked as usize == sub.rewards.len() && !p.milestone {
            p.milestone = true;
            if let Some(completed) = w.research.doctrines.completed_subdoctrines.get_mut(owner as usize)
                && !completed.contains(&p.sub)
            {
                completed.push(p.sub.clone());
            }
            if let Some(grand) = data.nodes.get(&p.grand)
                && let Some(index) = grand.tracks.iter().position(|t| t == &track)
                && let Some(effect) = grand.milestones.get(index).and_then(|r| r.effect.as_ref())
            {
                effects.push((owner, effect.clone()));
            }
        }
        changed.push(owner);
    }
    changed.sort_unstable();
    changed.dedup();
    for owner in changed {
        host.refresh_country_mods_of(w, owner);
        host.refresh_template_combat_of(w, owner);
    }
    for (owner, effect) in effects {
        host.run_effects(w, &effect, CountryId(owner));
    }
}

pub fn faction_mastery_sharing_valid(w: &World) -> bool {
    w.diplomacy.factions.mastery_sharing_month.is_none_or(|day| day <= w.day && date_of(day).2 == 1)
}

pub fn state_faction_mastery_sharing(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.item(&mut w.diplomacy.factions.mastery_sharing_month);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "faction doctrine sharing settlement");
    if !faction_mastery_sharing_valid(w) {
        b.fail("invalid faction doctrine sharing settlement month");
    }
}
