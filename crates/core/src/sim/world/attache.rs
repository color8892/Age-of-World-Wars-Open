//! Military attachés: a country sends one to a country at war (a diplomatic request the receiver
//! accepts), pays political and command power, and learns from the fighting. See
//! docs/country.md#military-attaches.
use super::{Bin, World};
use crate::sim::CountryId;
use crate::sim::opinion_modifiers::change_opinion_modifier;
use crate::sim::opinion_modifiers::checked_script_opinion_milli;
use crate::sim::opinion_modifiers::diplomatic_opinion_milli;
use crate::sim::unit_doctrine_mastery::unit_mastery_rule;
use crate::sim::world_autonomy::add_autonomy_score;

/// The idea a country with foreign attachés holds (`common/ideas/zzz_generic.txt`).
const RECEIVED_ATTACHE: &str = "received_attache";

pub use aoww_world::inspection::has_attache_from;

/// Whether `sender` may send an attaché to `receiver`: both alive, `receiver` at war but not
/// with `sender`, none sent there yet, and `sender` has `BASE_SEND_ATTACHE_COST` political and
/// `BASE_SEND_ATTACHE_CP_COST` command power.
pub fn can_send_attache(w: &World, sender: CountryId, receiver: CountryId) -> bool {
    let (s, r) = (sender.index(), receiver.index());
    let d = &w.st.defines;
    sender != receiver
        && s < w.st.n_countries
        && r < w.st.n_countries
        && w.alive.get(s).copied().unwrap_or(false)
        && w.alive.get(r).copied().unwrap_or(false)
        && w.wars.any(receiver.raw())
        && !w.wars.at_war(sender.raw(), receiver.raw())
        && !has_attache_from(w, receiver, sender)
        && w.politics.political_power.get(s).copied().unwrap_or(0) as f64 >= d.attache_pp_cost as f64 * 100.0
        && w.experience.command_power.get(s).copied().unwrap_or(0) as f64 >= d.attache_cp_cost as f64 * 100.0
}

/// An AI receiver's answer: `DIPLOMACY_ACCEPT_ATTACHE_BASE` ("help is welcome"), with
/// `_OPINION_PENALTY` while its diplomatic opinion of the sender is below `_OPINION_TRASHHOLD`.
/// When that opinion is unknown, only scripted opinion modifiers between the two can bring the
/// penalty (an engine estimate).
pub(crate) fn ai_accepts_attache(w: &World, sender: CountryId, receiver: CountryId) -> bool {
    let d = &w.st.defines;
    let below = match diplomatic_opinion_milli(w, receiver.raw(), sender.raw()) {
        Some(opinion) => (opinion as f32 / 1000.0) < d.attache_accept_opinion_threshold,
        None => {
            let Some(scripted) = checked_script_opinion_milli(w, receiver.raw(), sender.raw(), false) else {
                return false;
            };
            w.diplomacy.opinions.modifiers.iter().any(|(a, b, _)| *a == receiver && *b == sender)
                && (scripted as f32 / 1000.0) < d.attache_accept_opinion_threshold
        }
    };
    let penalty = if below { d.attache_accept_opinion_penalty } else { 0.0 };
    d.attache_accept_base + penalty > 0.0
}

/// An accepted attaché: the sender pays, the receiver gains `received_attache` and an
/// `attache_sent` opinion of the sender, each of its enemies an `attache_sent_to_enemy` one,
/// and the sender the `attache_sent` static modifier while it keeps attachés abroad.
pub(crate) fn establish_attache(w: &mut World, sender: CountryId, receiver: CountryId) -> bool {
    if !crate::sim::attache::can_send_attache(w, sender, receiver) {
        return false;
    }
    let d = &w.st.defines;
    let pp = aoww_types::cast::f64_to_i32((d.attache_pp_cost as f64 * 100.0).round());
    let cp = aoww_types::cast::f64_to_i32((d.attache_cp_cost as f64 * 100.0).round());
    if let Some(slot) = w.politics.political_power.get_mut(sender.index()) {
        *slot -= pp;
    }
    if let Some(slot) = w.experience.command_power.get_mut(sender.index()) {
        *slot -= cp;
    }
    let at = w.people.attaches.binary_search(&(sender.raw(), receiver.raw())).unwrap_or_else(|i| i);
    w.people.attaches.insert(at, (sender.raw(), receiver.raw()));
    crate::sim::idea_lifecycle::grant_idea(w, receiver.raw(), RECEIVED_ATTACHE);
    change_opinion_modifier(w, receiver.raw(), sender.raw(), "attache_sent", false);
    let enemies: Vec<u16> = w.wars.enemies(receiver.raw()).collect();
    for e in enemies {
        change_opinion_modifier(w, e, sender.raw(), "attache_sent_to_enemy", false);
    }
    crate::sim::world_country::refresh_country_mods_of(w, sender.raw());
    true
}

/// `recall_attache = TAG`, and an attaché whose host is no longer at war: it comes home, the
/// opinions it caused go, and the host loses `received_attache` with its last attaché.
pub(crate) fn recall_attache(w: &mut World, sender: CountryId, receiver: CountryId) -> bool {
    let Ok(at) = w.people.attaches.binary_search(&(sender.raw(), receiver.raw())) else { return false };
    w.people.attaches.remove(at);
    change_opinion_modifier(w, receiver.raw(), sender.raw(), "attache_sent", true);
    // An enemy keeps its grudge only while the sender has an attaché with another of its enemies.
    let holders: Vec<u16> = w
        .diplomacy
        .opinions
        .modifiers
        .iter()
        .filter(|(_, b, id)| *b == sender && id == "attache_sent_to_enemy")
        .map(|(a, _, _)| *a)
        .collect();
    for e in holders {
        if !w.people.attaches.iter().any(|&(s, r)| s == sender && w.wars.at_war(e, r)) {
            change_opinion_modifier(w, e, sender.raw(), "attache_sent_to_enemy", true);
        }
    }
    if !w.people.attaches.iter().any(|&(_, r)| r == receiver) {
        crate::sim::idea_lifecycle::revoke_idea(w, receiver.raw(), RECEIVED_ATTACHE);
    }
    crate::sim::world_country::refresh_country_mods_of(w, sender.raw());
    true
}

/// Daily: attachés whose host is at peace or at war with the sender, or with a side gone,
/// come home.
pub(super) fn tick_attaches(w: &mut World) {
    if w.people.attaches.is_empty() {
        return;
    }
    let done: Vec<(u16, u16)> = w
        .people
        .attaches
        .iter()
        .copied()
        .filter(|&(s, r)| {
            !w.alive.get(s as usize).copied().unwrap_or(false)
                || !w.alive.get(r as usize).copied().unwrap_or(false)
                || !w.wars.any(r)
                || w.wars.at_war(s, r)
        })
        .collect();
    for (s, r) in done {
        recall_attache(w, CountryId(s), CountryId(r));
    }
    // Only current subject-master relations count; recall/war cleanup happens first.
    for i in 0..w.people.attaches.len() {
        let Some(&(sender, receiver)) = w.people.attaches.get(i) else {
            continue;
        };
        let (subject, score) = if w.diplomacy.subjects.overlord.get(sender as usize).copied().flatten() == Some(receiver) {
            (sender, w.st.defines.attache_to_overlord)
        } else if w.diplomacy.subjects.overlord.get(receiver as usize).copied().flatten() == Some(sender) {
            (receiver, w.st.defines.attache_to_subject)
        } else {
            continue;
        };
        let factor = (1.0
            + w.countries.country_mods.get(subject as usize).map_or(0.0, |m| m.autonomy_gain_global_factor as f64)
            + crate::sim::trade::subject_tier(w, subject).map_or(0.0, |t| t.autonomy_gain_global_factor))
        .max(0.0);
        add_autonomy_score(w, CountryId(subject), score as f64 * factor);
    }
}

/// `ATTACHE_XP_SHARE` of the army experience each host earned in combat today goes to the
/// countries with attachés there (hundredths, rounded down per attaché).
pub(super) fn share_attache_experience(w: &mut World, earned: &[i32]) {
    if w.people.attaches.is_empty() {
        return;
    }
    let share = w.st.defines.attache_xp_share as f64;
    for i in 0..w.people.attaches.len() {
        let Some(&(s, r)) = w.people.attaches.get(i) else {
            continue;
        };
        let gain = aoww_types::cast::f64_to_i32((earned.get(r as usize).copied().unwrap_or(0).max(0) as f64 * share).floor());
        if let Some(xp) = w.experience.army_experience.get_mut(s as usize) {
            *xp = xp.saturating_add(gain).clamp(0, 50_000);
        }
    }
}

/// Unit-generated track mastery only; no recursive natural grant is used
/// for recipients, and script or attaché receipts never become a source.
pub(super) fn share_attache_unit_mastery(w: &mut World, host: u16, track: &str, previous: u32, current: u32) {
    let share = w.st.defines.attache_mastery_transfer as f64;
    if !share.is_finite() || share <= 0.0 || current <= previous || w.alive.get(host as usize) != Some(&true) || !w.wars.any(host) {
        return;
    }
    let share = share.min(1.0);
    let before = aoww_types::cast::f64_to_u32((previous as f64 * share).floor());
    let after = aoww_types::cast::f64_to_u32((current as f64 * share).floor());
    if after <= before {
        return;
    }
    let receivers: Vec<u16> = w
        .people
        .attaches
        .iter()
        .filter_map(|&(sender, receiver)| {
            (receiver == host
                && sender != host
                && w.alive.get(sender as usize) == Some(&true)
                && !w.wars.at_war(sender, host)
                && unit_mastery_rule(w, CountryId(sender), track).is_some())
            .then_some(sender)
        })
        .collect();
    for sender in receivers {
        crate::sim::doctrine_progress::add_doctrine_mastery(w, CountryId(sender), track, (after - before) as f64 / 1000.0);
    }
}

pub(super) use aoww_world::shared_reads::attache_modifiers;

/// The attachés, sorted by (sender, receiver).
pub(super) fn state_attaches(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.people.attaches);
    if !b.writing() && !b.is_err() {
        let n = w.st.n_countries;
        if w.people.attaches.windows(2).any(|p| matches!(p, [a, b] if a >= b))
            || w.people.attaches.iter().any(|&(s, r)| s == r || s as usize >= n || r as usize >= n)
        {
            b.fail("invalid military attachés");
        }
    }
}
