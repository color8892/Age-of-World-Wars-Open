//! Doctrine mastery reserves, timed script sources and branch unit exposures.
//! Track selectors and rates come from installed data; the executable's
//! manpower curve remains the documented estimate in unit_doctrine_mastery.
use crate::character_traits::advisor_trait_modifiers;
use crate::faction_doctrine_sharing::tick_faction_doctrine_sharing;
use crate::faction_theaters::faction_theater_unit_mastery_recipient;
use crate::targeted_runtime_state::selected_targeted_instances;
use crate::{Bin, CommandError, PoliticsHost, World};
use aoww_script::Script;
use aoww_types::CountryId;
use aoww_world::types::{AirWing, NavalMission};
use std::collections::{BTreeMap, BTreeSet};

mod naval_unit;

pub use aoww_country::doctrines::{MasteryBank, MasteryTimedEffect};

/// Prepared before combat casualties alter the source. The settlement caller
/// supplies only zones whose complete combat batch was actually accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchMasteryContribution {
    pub zone: u16,
    pub owner: u16,
    pub track: String,
    pub micro: u64,
    /// Accepted source-weighted micro contribution times commander fraction,
    /// encoded as f64 bits to keep the snapshot comparable and ephemeral.
    pub theater: Vec<(u16, u64)>,
}

pub fn prepare_naval_unit_mastery(
    w: &World,
    host: &dyn PoliticsHost,
    exposure: &[(u64, u32, bool)],
    training: bool,
) -> Vec<BranchMasteryContribution> {
    naval_unit::prepare_naval_unit_mastery(w, host, naval_unit::Exposure::Reported(exposure), training)
}

/// Read-only amount accepted by the current unfinished track, in stored millipoints.
pub fn doctrine_mastery_bank_withdrawable(w: &World, host: &dyn PoliticsHost, owner: CountryId, track: &str) -> u32 {
    mastery_remaining(w, host, owner, track).unwrap_or(0).min(doctrine_mastery_bank(w, host, owner, track))
}

/// A failed withdrawal changes neither the reserve nor the doctrine. It
/// must go into an active unfinished track and cannot exceed its next work.
pub fn check_use_doctrine_mastery_bank(
    w: &World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    track: &str,
    amount: f64,
) -> Result<u32, String> {
    if !amount.is_finite() || amount <= 0.0 || amount * 1000.0 > u32::MAX as f64 {
        return Err("invalid reserved mastery amount".into());
    }
    let milli = aoww_types::cast::f64_to_u32((amount * 1000.0).round());
    if milli == 0 {
        return Err("reserved mastery amount is below storage precision".into());
    }
    let remaining = mastery_remaining(w, host, owner, track).ok_or("no active unfinished mastery track")?;
    if milli > remaining || milli > doctrine_mastery_bank(w, host, owner, track) {
        return Err("insufficient reserve or remaining doctrine work".into());
    }
    Ok(milli)
}

/// Installed docs define four generated modifier families and the native
/// land/air/naval aliases. Query raw maps so arbitrary doctrine IDs are
/// supported without a fixed-size list in CountryMods.
pub fn doctrine_mastery_gain_factor(w: &World, host: &dyn PoliticsHost, owner: CountryId, track: &str) -> Option<f64> {
    let c = owner.index();
    let grand = mastery_track_grand(w, host, owner, track)?;
    let progress = w.research.doctrines.doctrine_progress.get(c).and_then(|v| v.iter().find(|p| p.track == track));
    let mut keys = BTreeSet::from([
        format!("{}_track_mastery_gain_factor", grand.folder),
        format!("{}_mastery_gain_factor", grand.id),
        format!("{track}_track_mastery_gain_factor"),
        format!("{}_mastery_gain_factor", grand.folder),
    ]);
    if let Some(p) = progress {
        keys.insert(format!("{}_mastery_gain_factor", p.sub));
    }
    let mut factor = 0.0_f64;
    let mut add = |key: &str, value: f64| -> Option<()> {
        if keys.contains(key) {
            if !value.is_finite() {
                return None;
            }
            factor += value;
        }
        Some(())
    };
    for id in w.politics.ideas.get(c).into_iter().flatten() {
        if let Some(idea) = w.st.idea_data.ideas.get(id) {
            for key in &keys {
                if let Some(value) = idea.modifiers.get(key) {
                    add(key, *value as f64)?;
                }
            }
        }
    }
    for id in w.research.doctrines.grand_doctrines.get(c).into_iter().flatten() {
        if let Some(node) = w.st.doctrine_data.nodes.get(id) {
            for key in &keys {
                if let Some(value) = node.modifiers.get(key) {
                    add(key, *value as f64)?;
                }
            }
        }
    }
    for p in w.research.doctrines.doctrine_progress.get(c).into_iter().flatten() {
        if let Some(node) = w.st.doctrine_data.nodes.get(&p.sub) {
            for key in &keys {
                if let Some(value) = node.modifiers.get(key) {
                    add(key, *value as f64)?;
                }
            }
        }
    }
    for reward in crate::doctrine_progress::active_doctrine_rewards(w, owner) {
        for key in &keys {
            if let Some(value) = reward.modifiers.get(key) {
                add(key, *value as f64)?;
            }
        }
    }
    for (key, value) in advisor_trait_modifiers(w, c) {
        add(&key, value as f64)?;
    }
    if let Some(leader) = w.people.country_leaders.get(c).and_then(|p| p.as_ref()) {
        for id in &leader.traits {
            for (key, value) in w.st.leader_traits.get(id).into_iter().flatten() {
                add(key, *value as f64)?;
            }
        }
    }
    for (key, value) in aoww_world::shared_reads::attache_modifiers(w, owner.index()) {
        add(&key, value as f64)?;
    }
    for id in w.countries.country_dynamic_mods.get(c).into_iter().flatten() {
        let Some(block) = w.st.doctrine_data.dynamic_mastery_modifiers.get(id) else { continue };
        let selected: Vec<_> = block.items.iter().filter(|i| i.key.as_deref().is_some_and(|k| keys.contains(k))).collect();
        if selected.is_empty() {
            continue;
        }
        if let Some(enable) = block.get("enable").and_then(|v| v.as_block()) {
            match host.script_trigger(w, enable, owner) {
                Some(true) => {}
                Some(false) => continue,
                None => return None,
            }
        }
        for item in selected {
            if let Some(key) = item.key.as_deref() {
                add(key, host.country_script_number(w, &item.value, owner)?)?;
            }
        }
    }
    for &(id, end) in w.statecraft.decisions.decisions_active.get(c).into_iter().flatten() {
        if end > w.day
            && let Some(block) = w.st.decision_data.decisions.get(id as usize).and_then(|d| d.modifier.as_ref())
        {
            for item in &block.items {
                if let Some(key) = item.key.as_deref().filter(|k| keys.contains(*k)) {
                    add(key, host.country_script_number(w, &item.value, owner)?)?;
                }
            }
        }
    }
    for active in selected_targeted_instances(w, owner).ok()? {
        if let Some(block) =
            w.st.targeted_decisions
                .find_record(&active.category_id, &active.decision_id)
                .and_then(|d| d.raw_body.get("modifier"))
                .and_then(|v| v.as_block())
        {
            for item in &block.items {
                if let Some(key) = item.key.as_deref().filter(|k| keys.contains(*k)) {
                    add(key, host.country_script_number(w, &item.value, owner)?)?;
                }
            }
        }
    }
    for row in &w.research.doctrines.mastery_effects {
        if mastery_effect_matches(w, host, row, owner, track) {
            factor += row.bonus;
        }
    }
    factor.is_finite().then_some((1.0 + factor).max(0.0))
}

pub fn doctrine_mastery_bank(w: &World, host: &dyn PoliticsHost, owner: CountryId, track: &str) -> u32 {
    let Some(grand) = mastery_track_grand(w, host, owner, track) else { return 0 };
    w.research
        .doctrines
        .doctrine_mastery_banks
        .iter()
        .find(|p| p.owner == owner && p.grand == grand.id && p.track == track)
        .map_or(0, |p| p.milli)
}

pub fn use_doctrine_mastery_bank(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    track: &str,
    amount: f64,
) -> Result<(), CommandError> {
    let milli = check_use_doctrine_mastery_bank(w, host, owner, track, amount).map_err(|reason| match reason.as_str() {
        "invalid reserved mastery amount" | "reserved mastery amount is below storage precision" => CommandError::invalid(reason),
        "insufficient reserve or remaining doctrine work" => CommandError::insufficient(reason),
        _ => CommandError::forbidden(reason),
    })?;
    let grand = mastery_track_grand(w, host, owner, track).ok_or(CommandError::forbidden("no active unfinished mastery track"))?.id.clone();
    let at = w
        .research
        .doctrines
        .doctrine_mastery_banks
        .iter()
        .position(|p| p.owner == owner && p.grand == grand && p.track == track)
        .ok_or_else(|| CommandError::insufficient("insufficient reserve or remaining doctrine work"))?;
    if let Some(row) = w.research.doctrines.doctrine_mastery_banks.get_mut(at) {
        row.milli -= milli;
    }
    w.research.doctrines.doctrine_mastery_banks.retain(|p| p.milli != 0 || p.remainder_micro != 0);
    crate::doctrine_progress::add_doctrine_mastery(w, host, owner, track, milli as f64 / 1000.0);
    Ok(())
}

/// Prepare the same real service batches the combat adapter submits.
/// Refused wings produce no source; no reserve aircraft are counted.
pub fn prepare_active_air_unit_mastery(world: &World, host: &dyn PoliticsHost, hours: u32) -> Vec<BranchMasteryContribution> {
    prepare_active_air_unit_mastery_from(world, host, hours, |_, wing| host.air_mission_sorties_and_efficiency_if_unblocked(world, wing))
}

/// `prepare_active_air_unit_mastery` with each wing's (sorties, efficiency), `None` when its
/// mission is blocked, given in wing order by a caller that already assessed this World.
pub fn prepare_active_air_unit_mastery_assessed(
    world: &World,
    host: &dyn PoliticsHost,
    hours: u32,
    unblocked: &[Option<(u32, u8)>],
) -> Vec<BranchMasteryContribution> {
    prepare_active_air_unit_mastery_from(world, host, hours, |i, wing| {
        let known = unblocked.get(i).copied().flatten();
        debug_assert_eq!(known, host.air_mission_sorties_and_efficiency_if_unblocked(world, wing), "stale assessment for wing {}", wing.id);
        known
    })
}

fn prepare_active_air_unit_mastery_from(
    world: &World,
    host: &dyn PoliticsHost,
    hours: u32,
    unblocked: impl Fn(usize, &AirWing) -> Option<(u32, u8)>,
) -> Vec<BranchMasteryContribution> {
    let mut exposure = Vec::new();
    let mut sortie_batches = host.aircraft_sortie_batcher(world);
    for (index, wing) in world.air.wings.iter().enumerate() {
        if world.alive.get(wing.owner as usize) != Some(&true) {
            continue;
        }
        if !host.air_hour_wing_combat_allowed(world, wing.id) || wing.target_zone.is_some_and(|z| !host.air_hour_zone_allowed(world, z)) {
            continue;
        }
        if host.air_wing_combat_group_is_fighter_sweep_or_intercept(world, wing).is_none() {
            continue;
        }
        let Some((planes, efficiency)) = unblocked(index, wing) else {
            continue;
        };
        if planes == 0 {
            continue;
        }
        if world.air.air_service.aircraft_service.wing_assignment(wing.id).is_some() {
            let Ok(batches) = sortie_batches(wing, planes, efficiency) else {
                continue;
            };
            exposure.extend(
                batches
                    .into_iter()
                    .filter(|(model, _)| host.aircraft_batch_mission_supported(world, wing, *model))
                    .map(|(model, planes)| (wing.id, model, planes, hours)),
            );
        } else if host.aircraft_batch_mission_supported(world, wing, None) {
            exposure.push((wing.id, None, planes, hours));
        }
    }
    // Accepted zones can contain neutral countries. Require an actual
    // opposing prepared wing so a different country's battle pays neither
    // neutral sorties nor a mission-incompatible named batch.
    let participants: BTreeSet<u32> = exposure.iter().filter(|(_, _, planes, _)| *planes > 0).map(|(id, _, _, _)| *id).collect();
    let wing_by_id = first_wing_by_id(world);
    let mut participants_by_zone = BTreeMap::<Option<u16>, Vec<&AirWing>>::new();
    for wing in world.air.wings.iter().filter(|w| participants.contains(&w.id)) {
        participants_by_zone.entry(wing.target_zone).or_default().push(wing);
    }
    let combat: Vec<_> = exposure
        .into_iter()
        .filter(|(id, _, _, _)| {
            let Some(&wing) = wing_by_id.get(id) else { return false };
            participants_by_zone.get(&wing.target_zone).into_iter().flatten().any(|enemy| {
                world.wars.at_war(wing.owner, enemy.owner)
                    && [wing, enemy].iter().any(|w| host.air_wing_combat_group_is_fighter_sweep_or_intercept(world, w) == Some(true))
            })
        })
        .collect();
    // Every wing here passed the unblocked filter above on this same World.
    prepare_air_unit_mastery_rows(world, host, &combat, false, false)
}

/// Mission sources are prepared per real elapsed hour and share the same
/// accepted zone budget as combat. The caller excludes zones with a combat
/// source that hour, so patrol work and combat do not count twice.
pub fn prepare_active_naval_mission_mastery(w: &World, host: &dyn PoliticsHost, hours: u32) -> Vec<BranchMasteryContribution> {
    naval_unit::prepare_naval_unit_mastery(w, host, naval_unit::Exposure::Active(hours), false)
}

pub fn prepare_air_unit_mastery(
    world: &World,
    host: &dyn PoliticsHost,
    exposure: &[(u32, Option<u32>, u32, u32)],
    training: bool,
) -> Vec<BranchMasteryContribution> {
    prepare_air_unit_mastery_rows(world, host, exposure, training, !training)
}

/// The wing a linear search by id would find, for every id.
fn first_wing_by_id(world: &World) -> BTreeMap<u32, &AirWing> {
    let mut by_id = BTreeMap::new();
    for wing in &world.air.wings {
        by_id.entry(wing.id).or_insert(wing);
    }
    by_id
}

fn prepare_air_unit_mastery_rows(
    world: &World,
    host: &dyn PoliticsHost,
    exposure: &[(u32, Option<u32>, u32, u32)],
    training: bool,
    check_blocked: bool,
) -> Vec<BranchMasteryContribution> {
    let training_factor = if training { world.st.defines.mastery_training_factor as f64 } else { 1.0 };
    if !training_factor.is_finite() || training_factor <= 0.0 {
        return Vec::new();
    }
    let mut out = BTreeMap::<(u16, u16, String), u64>::new();
    let mut theater = BTreeMap::<(u16, u16, String), BTreeMap<u16, f64>>::new();
    let mut used = BTreeMap::<u32, u32>::new();
    let mut exposure = exposure.to_vec();
    exposure.sort_by_key(|&(wing, model, _, _)| (wing, model));
    let wing_by_id = first_wing_by_id(world);
    for (id, model, planes, hours) in exposure {
        let Some(&wing) = wing_by_id.get(&id) else { continue };
        if world.alive.get(wing.owner as usize) != Some(&true) {
            continue;
        }
        let Some(zone) = wing.target_zone.filter(|z| (*z as usize) < world.st.num_air_zones) else { continue };
        // Target zones are the strategic-region identity used by theater
        // appointments. A reachable target province supplies that identity;
        // the departure airbase cannot substitute its different region.
        let recipient = host
            .first_reachable_air_province(world, wing, model, zone)
            .and_then(|p| faction_theater_unit_mastery_recipient(world, host, CountryId(wing.owner), aoww_types::cast::to_u32(p)));
        debug_assert!(training || check_blocked || !host.air_mission_blocked(world, wing), "blocked wing {} in exposure", wing.id);
        if check_blocked && host.air_mission_blocked(world, wing) {
            continue;
        }
        if !training && !host.aircraft_batch_mission_supported(world, wing, model) {
            continue;
        }
        let budget = used.entry(id).or_default();
        let planes = planes.min(wing.count.saturating_sub(*budget));
        *budget += planes;
        if planes == 0 || hours == 0 {
            continue;
        }
        let Some((airframe, manpower, types)) = host.aircraft_model_manpower_and_types(world, wing, model) else {
            continue;
        };
        if !manpower.is_finite() || manpower <= 0.0 {
            continue;
        }
        for track in unit_mastery_tracks(world, host, CountryId(wing.owner), &["air"]) {
            let Some(rule) = host.unit_mastery_rule(world, CountryId(wing.owner), &track) else { continue };
            if !rule.equipment.iter().any(|id| id == &airframe || types.contains(id)) {
                continue;
            }
            let value = planes as f64 * manpower * hours.min(24) as f64 / 24.0
                * rule.multiplier
                * training_factor
                * host.unit_mastery_contribution_scale();
            if !value.is_finite() || value <= 0.0 {
                continue;
            }
            let key = (zone, wing.owner, track);
            let micro = aoww_types::cast::f64_to_u64(value.round().min(u64::MAX as f64));
            let row = out.entry(key.clone()).or_default();
            *row = row.saturating_add(micro);
            if let Some((country, fraction)) = recipient.filter(|(_, fraction)| *fraction > 0.0) {
                *theater.entry(key).or_default().entry(country).or_default() += micro as f64 * fraction;
            }
        }
    }
    out.into_iter()
        .map(|(key, micro)| {
            let shares = theater.remove(&key).unwrap_or_default().into_iter().map(|(c, n)| (c, n.to_bits())).collect();
            let (zone, owner, track) = key;
            BranchMasteryContribution { zone, owner, track, micro, theater: shares }
        })
        .collect()
}

pub fn naval_mission_mastery_factor(w: &World, mission: NavalMission) -> f64 {
    // Engine enum order differs from vanilla: map by the original mission.
    let index = match mission {
        NavalMission::Hold => 0,
        NavalMission::Patrol => 1,
        NavalMission::StrikeForce => 2,
        NavalMission::ConvoyRaiding => 3,
        NavalMission::ConvoyEscort => 4,
        NavalMission::Training => 7,
        NavalMission::NavalInvasionSupport => 9,
        NavalMission::MineLaying => 5,
        NavalMission::MineSweeping => 6,
    };
    w.st.defines.naval_mission_mastery_factors.get(index).copied().filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(0.0)
}

pub fn settle_branch_unit_mastery(
    w: &mut World,
    host: &dyn crate::PoliticsMilitaryHost,
    prepared: &[BranchMasteryContribution],
    accepted_zones: &BTreeSet<u16>,
) {
    let mut contribution = BTreeMap::<(u16, String), u64>::new();
    let mut weighted = BTreeMap::<(u16, String), BTreeMap<u16, f64>>::new();
    for row in prepared {
        if accepted_zones.contains(&row.zone) {
            let value = contribution.entry((row.owner, row.track.clone())).or_default();
            *value = value.saturating_add(row.micro);
            for &(recipient, bits) in &row.theater {
                let micro = f64::from_bits(bits);
                if micro.is_finite() && micro > 0.0 {
                    *weighted.entry((row.owner, row.track.clone())).or_default().entry(recipient).or_default() += micro;
                }
            }
        }
    }
    let shares = weighted
        .into_iter()
        .filter_map(|(key, recipients)| {
            let total = *contribution.get(&key)?;
            if total == 0 {
                return None;
            }
            Some((key, recipients.into_iter().map(|(c, micro)| (c, micro / total as f64)).collect()))
        })
        .collect();
    host.gain_unit_mastery_contributions_with_theater_recipients(w, contribution, shares);
}

pub fn mastery_track_grand<'a>(
    w: &'a World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    track: &str,
) -> Option<&'a aoww_data::doctrines::DoctrineNode> {
    if w.alive.get(owner.index()) != Some(&true) {
        return None;
    }
    let definition = w.st.doctrine_data.tracks.get(track)?;
    if definition.active.as_ref().is_some_and(|a| host.script_trigger(w, a, owner) != Some(true)) {
        return None;
    }
    w.research
        .doctrines
        .grand_doctrines
        .get(owner.index())?
        .iter()
        .find_map(|id| w.st.doctrine_data.nodes.get(id).filter(|grand| grand.tracks.iter().any(|t| t == track)))
}

pub fn unit_mastery_tracks(w: &World, host: &dyn PoliticsHost, owner: CountryId, folders: &[&str]) -> Vec<String> {
    let mut tracks = BTreeSet::new();
    for id in w.research.doctrines.grand_doctrines.get(owner.index()).into_iter().flatten() {
        let Some(grand) = w.st.doctrine_data.nodes.get(id).filter(|g| folders.contains(&g.folder.as_str())) else { continue };
        for track in &grand.tracks {
            if mastery_track_grand(w, host, owner, track).is_some() {
                tracks.insert(track.clone());
            }
        }
    }
    tracks.into_iter().collect()
}

fn mastery_effect_matches(w: &World, host: &dyn PoliticsHost, row: &MasteryTimedEffect, owner: CountryId, track: &str) -> bool {
    let Some(grand) = mastery_track_grand(w, host, owner, track) else { return false };
    let progress = w.research.doctrines.doctrine_progress.get(owner.index()).and_then(|v| v.iter().find(|p| p.track == track));
    row.owner == owner
        && row.start_day <= w.day
        && w.day < row.end_day
        && row.folder.as_ref().is_none_or(|f| f == &grand.folder)
        && row.grand.as_ref().is_none_or(|g| g == &grand.id)
        && row.sub.as_ref().is_none_or(|s| progress.is_some_and(|p| &p.sub == s))
        && row.track.as_ref().is_none_or(|t| t == track)
        && row.index.is_none_or(|i| grand.tracks.get(i as usize).is_some_and(|t| t == track))
}

fn mastery_effect_filters_valid(w: &World, row: &MasteryTimedEffect) -> bool {
    let data = &w.st.doctrine_data;
    row.folder.as_ref().is_none_or(|f| data.nodes.values().any(|n| &n.folder == f))
        && row.grand.as_ref().is_none_or(|g| data.nodes.get(g).is_some_and(|n| !n.folder.is_empty() && !n.tracks.is_empty()))
        && row.sub.as_ref().is_none_or(|s| data.nodes.get(s).is_some_and(|n| !n.track.is_empty() || !n.sub_tracks.is_empty()))
        && row.track.as_ref().is_none_or(|t| data.tracks.contains_key(t))
}

pub fn bank_doctrine_mastery(w: &mut World, host: &dyn PoliticsHost, owner: CountryId, track: &str, milli: u32) {
    let Some(grand) = mastery_track_grand(w, host, owner, track).map(|p| p.id.clone()) else { return };
    let rate = w.st.defines.mastery_bank_rate;
    let max = w.st.defines.mastery_bank_max;
    if !rate.is_finite() || rate <= 0.0 || !max.is_finite() || max <= 0.0 {
        return;
    }
    let incoming_micro = aoww_types::cast::f64_to_u64((f64::from(milli) * rate * 1_000_000.0).round().clamp(0.0, u64::MAX as f64));
    let cap = aoww_types::cast::f64_to_u32((max * 1000.0).floor().clamp(0.0, u32::MAX as f64));
    if incoming_micro == 0 || cap == 0 {
        return;
    }
    let at = w
        .research
        .doctrines
        .doctrine_mastery_banks
        .binary_search_by(|p| (p.owner, p.grand.as_str(), p.track.as_str()).cmp(&(owner.raw(), grand.as_str(), track)))
        .unwrap_or_else(|i| {
            w.research
                .doctrines
                .doctrine_mastery_banks
                .insert(i, MasteryBank { owner: owner.raw(), grand, track: track.into(), ..Default::default() });
            i
        });
    let Some(row) = w.research.doctrines.doctrine_mastery_banks.get_mut(at) else { return };
    let incoming = incoming_micro.saturating_add(row.remainder_micro as u64);
    row.milli = row.milli.saturating_add(aoww_types::cast::to_u32((incoming / 1_000_000).min(u32::MAX as u64))).min(cap);
    row.remainder_micro = if row.milli == cap { 0 } else { (incoming % 1_000_000) as u32 };
}

fn mastery_remaining(w: &World, host: &dyn PoliticsHost, owner: CountryId, track: &str) -> Option<u32> {
    mastery_track_grand(w, host, owner, track)?;
    let p = w.research.doctrines.doctrine_progress.get(owner.index())?.iter().find(|p| p.track == track && !p.milestone)?;
    let node = w.st.doctrine_data.nodes.get(&p.sub)?;
    let needed: u64 = node.rewards.iter().skip(p.unlocked as usize).map(|r| r.mastery as u64).sum();
    Some(aoww_types::cast::to_u32(needed.saturating_sub(p.mastery as u64).min(u32::MAX as u64)))
}

pub fn apply_reserved_mastery(w: &mut World, host: &dyn PoliticsHost, owner: CountryId, track: &str) {
    let milli = mastery_remaining(w, host, owner, track).unwrap_or(0).min(doctrine_mastery_bank(w, host, owner, track));
    if milli > 0 {
        let _ = use_doctrine_mastery_bank(w, host, owner, track, milli as f64 / 1000.0);
    }
}

pub fn clear_inactive_mastery_banks(w: &mut World, owner: CountryId) {
    let active = w.research.doctrines.grand_doctrines.get(owner.index());
    w.research.doctrines.doctrine_mastery_banks.retain(|p| p.owner != owner || active.is_some_and(|a| a.contains(&p.grand)));
}

/// Ordinary script mastery applies to every matching active track,
/// including empty tracks whose gain is reserved. Validate all filters
/// before granting any reward or reserve; script grants are never shared.
pub fn grant_script_doctrine_mastery(w: &mut World, host: &dyn PoliticsHost, owner: CountryId, block: &Script) -> Result<(), String> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err("inactive mastery effect owner".into());
    }
    let amount = block
        .get("amount")
        .and_then(|v| host.country_script_number(w, v, owner))
        .filter(|n| n.is_finite() && *n >= 0.0 && *n * 1000.0 <= u32::MAX as f64)
        .ok_or("invalid mastery amount")?;
    let filter = |key: &str| -> Result<Option<String>, String> {
        block
            .get(key)
            .map(|v| v.as_str().map(str::to_owned).filter(|s| !s.is_empty()).ok_or_else(|| format!("invalid mastery {key} filter")))
            .transpose()
    };
    let index = block
        .get("index")
        .map(|v| {
            host.country_script_number(w, v, owner)
                .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n <= u32::MAX as f64)
                .map(aoww_types::cast::f64_to_u32)
                .ok_or("invalid mastery index")
        })
        .transpose()?;
    if block
        .items
        .iter()
        .any(|i| i.key.as_deref().is_none_or(|k| !matches!(k, "amount" | "folder" | "grand_doctrine" | "sub_doctrine" | "track" | "index")))
    {
        return Err("unsupported mastery effect field".into());
    }
    let row = MasteryTimedEffect {
        owner: owner.raw(),
        start_day: w.day,
        end_day: w.day.checked_add(1).ok_or("mastery date overflow")?,
        folder: filter("folder")?,
        grand: filter("grand_doctrine")?,
        sub: filter("sub_doctrine")?,
        track: filter("track")?,
        index,
        ..Default::default()
    };
    if !mastery_effect_filters_valid(w, &row) {
        return Err("unknown mastery effect filter".into());
    }
    let tracks: Vec<_> = unit_mastery_tracks(w, host, owner, &["land", "special_forces", "air", "naval"])
        .into_iter()
        .filter(|track| mastery_effect_matches(w, host, &row, owner, track))
        .collect();
    for track in tracks {
        crate::doctrine_progress::add_doctrine_mastery(w, host, owner, &track, amount);
    }
    Ok(())
}

/// Parse all documented filters before adding a timed source. Filters
/// remain live, so switching a subdoctrine cannot keep an old sub's bonus.
pub fn add_timed_doctrine_mastery(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    block: &Script,
    bonus: bool,
) -> Result<(), String> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err("inactive mastery effect owner".into());
    }
    let number = |key: &str| block.get(key).and_then(|v| host.country_script_number(w, v, owner));
    let days = aoww_types::cast::f64_to_u32(
        number("days")
            .filter(|v| v.is_finite() && *v >= 1.0 && v.fract() == 0.0 && *v <= u32::MAX as f64)
            .ok_or("invalid mastery effect duration")?,
    );
    let end_day = w.day.checked_add(days).ok_or("mastery effect expiry overflow")?;
    let value = number(if bonus { "bonus" } else { "amount" }).filter(|v| v.is_finite()).ok_or("invalid mastery effect amount")?;
    if block.get(if bonus { "amount" } else { "bonus" }).is_some() {
        return Err("mastery effect cannot mix flat and percentage sources".into());
    }
    if !bonus && (value < 0.0 || value * 1000.0 > u32::MAX as f64) {
        return Err("invalid daily mastery amount".into());
    }
    let filter = |key: &str| -> Result<Option<String>, String> {
        block
            .get(key)
            .map(|v| v.as_str().map(str::to_owned).filter(|s| !s.is_empty()).ok_or_else(|| format!("invalid mastery {key} filter")))
            .transpose()
    };
    let index = block
        .get("index")
        .map(|v| {
            host.country_script_number(w, v, owner)
                .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n <= u32::MAX as f64)
                .map(aoww_types::cast::f64_to_u32)
                .ok_or("invalid mastery index")
        })
        .transpose()?;
    let row = MasteryTimedEffect {
        owner: owner.raw(),
        start_day: w.day,
        end_day,
        last_day: None,
        name: filter("name")?.unwrap_or_default(),
        folder: filter("folder")?,
        grand: filter("grand_doctrine")?,
        sub: filter("sub_doctrine")?,
        track: filter("track")?,
        index,
        daily_milli: if bonus { 0 } else { aoww_types::cast::f64_to_u32((value * 1000.0).round()) },
        bonus: if bonus { value } else { 0.0 },
    };
    if block.items.iter().any(|i| {
        i.key.as_deref().is_none_or(|k| {
            !matches!(k, "days" | "amount" | "bonus" | "name" | "folder" | "grand_doctrine" | "sub_doctrine" | "track" | "index")
        })
    }) {
        return Err("unsupported mastery effect field".into());
    }
    if !mastery_effect_filters_valid(w, &row) {
        return Err("unknown mastery effect filter".into());
    }
    if row.daily_milli == 0 && row.bonus == 0.0 {
        return Ok(());
    }
    w.research.doctrines.mastery_effects.push(row);
    Ok(())
}

pub fn tick_daily_doctrine_mastery(w: &mut World, host: &dyn PoliticsHost) {
    w.research.doctrines.mastery_effects.retain(|p| p.end_day > w.day);
    let tracks: Vec<_> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .flat_map(|owner| {
            unit_mastery_tracks(w, host, CountryId(owner), &["land", "special_forces", "air", "naval"])
                .into_iter()
                .map(move |track| (owner, track))
        })
        .collect();
    let mut grants = BTreeMap::<(u16, String), u32>::new();
    for row in &w.research.doctrines.mastery_effects {
        if row.daily_milli == 0 || row.last_day == Some(w.day) {
            continue;
        }
        for (owner, track) in &tracks {
            if mastery_effect_matches(w, host, row, CountryId(*owner), track) {
                let n = grants.entry((*owner, track.clone())).or_default();
                *n = n.saturating_add(row.daily_milli);
            }
        }
    }
    for row in &mut w.research.doctrines.mastery_effects {
        if row.daily_milli != 0 {
            row.last_day = Some(w.day);
        }
    }
    for ((owner, track), milli) in grants {
        crate::doctrine_progress::add_doctrine_mastery(w, host, CountryId(owner), &track, milli as f64 / 1000.0);
    }
    tick_faction_doctrine_sharing(w, host);
}

pub fn branch_doctrine_mastery_valid(w: &World) -> bool {
    let max = aoww_types::cast::f64_to_u32((w.st.defines.mastery_bank_max * 1000.0).floor().clamp(0.0, u32::MAX as f64));
    w.research
        .doctrines
        .doctrine_mastery_banks
        .windows(2)
        .all(|p| matches!(p, [a, b] if (a.owner, &a.grand, &a.track) < (b.owner, &b.grand, &b.track)))
        && w.research.doctrines.doctrine_mastery_banks.iter().all(|p| {
            (p.owner as usize) < w.st.n_countries
                && (p.milli > 0 || p.remainder_micro > 0)
                && p.milli <= max
                && p.remainder_micro < 1_000_000
                && (p.milli < max || p.remainder_micro == 0)
                && w.research.doctrines.grand_doctrines.get(p.owner as usize).is_some_and(|g| g.contains(&p.grand))
                && w.st.doctrine_data.nodes.get(&p.grand).is_some_and(|g| g.tracks.contains(&p.track))
                && w.st.doctrine_data.tracks.contains_key(&p.track)
        })
        && w.research.doctrines.mastery_effects.iter().all(|p| {
            (p.owner as usize) < w.st.n_countries
                && p.start_day <= w.day
                && p.start_day < p.end_day
                && p.bonus.is_finite()
                && (p.daily_milli != 0 || p.bonus != 0.0)
                && !(p.daily_milli != 0 && p.bonus != 0.0)
                && p.last_day.is_none_or(|day| p.start_day <= day && day <= w.day && day < p.end_day)
                && mastery_effect_filters_valid(w, p)
                && [&p.folder, &p.grand, &p.sub, &p.track].iter().all(|id| id.as_ref().is_none_or(|s| !s.is_empty()))
        })
}

pub fn state_branch_doctrine_mastery(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.research.doctrines.doctrine_mastery_banks);
    b.vec(&mut w.research.doctrines.mastery_effects);
}
