//! Unit-generated doctrine mastery and deterministic daily contribution budgets.

use crate::LandHost;
pub use aoww_country::experience::UnitMasteryDaily;
use aoww_data::doctrines::MasteryRule;
use aoww_data::equipment::EquipmentData;
use aoww_data::units_data::SubUnit;
use aoww_save::Bin;
use aoww_types::{CountryId, cast};
pub use aoww_world::state::unit_doctrine_mastery::TheaterMasteryCarry;
use aoww_world::types::Division;
use aoww_world::{FULL, World, template_of};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const CONTRIBUTION_SCALE: f64 = 1_000_000.0;

pub fn daily_mastery_milli(contribution: u64, target: f64, monthly: f64, days: u32) -> u32 {
    if contribution == 0 || !target.is_finite() || target <= 0.0 || !monthly.is_finite() || monthly <= 0.0 || days == 0 {
        return 0;
    }
    let ratio = contribution as f64 / CONTRIBUTION_SCALE / target;
    let fraction = if ratio <= 1.0 { ratio * 0.5 } else { ratio / (1.0 + ratio) };
    cast::f64_to_u32((monthly * fraction / f64::from(days) * 1000.0).floor().clamp(0.0, f64::from(u32::MAX)))
}

fn unit_matches_mastery(equipment_data: &EquipmentData, rule: &MasteryRule, name: &str, unit: &SubUnit) -> bool {
    rule.sub_units.iter().any(|id| id == name)
        || rule.categories.iter().any(|category| unit.categories.contains(category))
        || (!rule.equipment.is_empty()
            && unit.need.iter().filter(|(_, n)| **n > 0).any(|(equipment, _)| {
                let categories = equipment_data.equipment_types(equipment);
                rule.equipment.iter().any(|category| category == equipment || categories.contains(category))
            }))
}

pub fn award_theater_mastery_transfer(w: &mut World, host: &dyn LandHost, recipient: u16, track: &str, milli: f64) {
    if !milli.is_finite() || milli <= 0.0 || w.alive.get(recipient as usize) != Some(&true) {
        return;
    }
    if host.mastery_track_grand(w, CountryId(recipient), track).is_none()
        || w.st
            .doctrine_data
            .tracks
            .get(track)
            .and_then(|t| t.active.as_ref())
            .is_some_and(|t| host.trigger(w, t, CountryId(recipient)) != Some(true))
    {
        return;
    }
    let key = (recipient, track);
    let at = match w.army_command.theater_mastery_carry.binary_search_by(|r| (r.recipient, r.track.as_str()).cmp(&key)) {
        Ok(i) => i,
        Err(i) => {
            w.army_command.theater_mastery_carry.insert(i, TheaterMasteryCarry { recipient, track: track.into(), micro: 0 });
            i
        }
    };
    let incoming = cast::f64_to_u64((milli * 1_000_000.0).round().clamp(0.0, u64::MAX as f64));
    let Some(row) = w.army_command.theater_mastery_carry.get_mut(at) else { return };
    let total = incoming.saturating_add(u64::from(row.micro));
    let paid = cast::to_u32((total / 1_000_000).min(u64::from(u32::MAX)));
    row.micro = cast::to_u32(total % 1_000_000);
    if row.micro == 0 {
        w.army_command.theater_mastery_carry.remove(at);
    }
    if paid > 0 {
        host.add_doctrine_mastery(w, CountryId(recipient), track, f64::from(paid) / 1000.0);
    }
}

pub fn theater_mastery_carry_valid(w: &World) -> bool {
    w.army_command.theater_mastery_carry.windows(2).all(|w| matches!(w, [a, b] if (a.recipient, &a.track) < (b.recipient, &b.track)))
        && w.army_command.theater_mastery_carry.iter().all(|r| {
            (r.recipient as usize) < w.st.n_countries
                && r.micro > 0
                && r.micro < 1_000_000
                && w.st.doctrine_data.tracks.contains_key(&r.track)
        })
}

pub fn state_theater_mastery_carry(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut w.army_command.theater_mastery_carry);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "theater mastery transfer carry");
    if !theater_mastery_carry_valid(w) {
        b.fail("invalid theater mastery transfer carry");
    }
}

pub fn clear_theater_mastery_carry_country(w: &mut World, c: u16) {
    w.army_command.theater_mastery_carry.retain(|r| r.recipient != c);
}

pub fn unit_mastery_month_days(w: &World, host: &dyn LandHost) -> u32 {
    host.month_days(w.day)
}

pub fn unit_mastery_rule<'a>(w: &'a World, host: &dyn LandHost, owner: CountryId, track: &str) -> Option<&'a MasteryRule> {
    if w.alive.get(owner.index()) != Some(&true) {
        return None;
    }
    let grand = host.mastery_track_grand(w, owner, track)?;
    let progress = w.research.doctrines.doctrine_progress.get(owner.index())?.iter().find(|p| p.track == track && p.grand == grand.id);
    let sub = progress.and_then(|p| w.st.doctrine_data.nodes.get(&p.sub));
    if sub.is_some_and(|s| !s.supports_track(track)) {
        return None;
    }
    let definition = w.st.doctrine_data.tracks.get(track)?;
    if definition.active.as_ref().is_some_and(|trigger| host.trigger(w, trigger, owner) != Some(true)) {
        return None;
    }
    sub.and_then(|s| s.mastery.as_ref()).or(definition.mastery.as_ref()).filter(|rule| rule.multiplier.is_finite() && rule.multiplier > 0.0)
}

pub fn gain_land_unit_mastery(w: &mut World, host: &dyn LandHost, exposure: &[(u32, u32)], training: bool) {
    w.experience.unit_mastery_daily.retain(|p| p.day == w.day);
    let mut hours: BTreeMap<u32, u32> = BTreeMap::new();
    for &(id, h) in exposure {
        let total = hours.entry(id).or_default();
        *total = total.saturating_add(h).min(24);
    }
    let training_factor = if training { w.st.defines.mastery_training_factor as f64 } else { 1.0 };
    if !training_factor.is_finite() || training_factor <= 0.0 {
        return;
    }
    let mut contribution: BTreeMap<(u16, String), u64> = BTreeMap::new();
    let mut theater_weighted: BTreeMap<(u16, String), BTreeMap<u16, f64>> = BTreeMap::new();
    let divisions: HashMap<u32, &Division> = w.divisions.iter().filter(|d| d.strength > 0).map(|d| (d.id, d)).collect();
    let sailing: BTreeSet<u32> = w.logistics.transit.sailings.iter().map(|s| s.division).collect();
    for (id, h) in hours {
        if h == 0 {
            continue;
        }
        let Some(&div) = divisions.get(&id) else { continue };
        if sailing.contains(&id) {
            continue;
        }
        let Some(template) = template_of(&w.training_state.templates, div) else { continue };
        let theater = host.faction_theater_unit_mastery_recipient(w, div.owner, div.loc);
        for track in host.unit_mastery_tracks(w, div.owner, &["land", "special_forces"]) {
            let Some(rule) = unit_mastery_rule(w, host, div.owner, &track) else { continue };
            for (name, count) in template.sub_units() {
                let Some(unit) = w.st.unit_data.get(name).filter(|_| count > 0) else { continue };
                if !unit_matches_mastery(&w.st.equipment, rule, name, unit) {
                    continue;
                }
                let value = count as f64 * unit.manpower.max(0) as f64 * div.strength.clamp(0, FULL) as f64 / FULL as f64 * h as f64 / 24.0
                    * rule.multiplier
                    * training_factor
                    * CONTRIBUTION_SCALE;
                if !value.is_finite() || value <= 0.0 {
                    continue;
                }
                let micro = cast::f64_to_u64(value.round().clamp(0.0, u64::MAX as f64));
                if let Some((recipient, fraction)) = theater.filter(|(_, fraction)| fraction.is_finite() && *fraction > 0.0) {
                    *theater_weighted.entry((div.owner.raw(), track.clone())).or_default().entry(recipient).or_default() +=
                        micro as f64 * fraction;
                }
                let total = contribution.entry((div.owner.raw(), track.clone())).or_default();
                *total = total.saturating_add(micro);
            }
        }
    }
    let shares = theater_weighted
        .into_iter()
        .filter_map(|(key, weighted)| {
            let n = contribution.get(&key).copied().unwrap_or(0);
            (n > 0).then_some((key, weighted.into_iter().map(|(recipient, micro)| (recipient, micro / n.max(1) as f64)).collect()))
        })
        .collect();
    gain_unit_mastery_contributions_with_theater_recipients(w, host, contribution, shares);
}

pub fn raw_unit_mastery_milli(w: &World, host: &dyn LandHost, contribution: u64, day: u32) -> u32 {
    let days = host.month_days(day);
    let value =
        daily_mastery_milli(contribution, w.st.defines.mastery_target_manpower as f64, w.st.defines.mastery_max_monthly as f64, days);
    if contribution == 0 {
        return 0;
    }
    let minimum = w.st.defines.mastery_min_daily;
    let ceiling =
        cast::f64_to_u32((w.st.defines.mastery_max_monthly as f64 / f64::from(days) * 1000.0).floor().clamp(0.0, f64::from(u32::MAX)));
    if minimum.is_finite() && minimum > 0.0 {
        value.max(cast::f64_to_u32((minimum * 1000.0).floor().clamp(0.0, f64::from(ceiling))))
    } else {
        value
    }
}

pub fn gain_unit_mastery_contributions_with_theater_recipients(
    w: &mut World,
    host: &dyn LandHost,
    contribution: BTreeMap<(u16, String), u64>,
    shares: BTreeMap<(u16, String), Vec<(u16, f64)>>,
) {
    w.experience.unit_mastery_daily.retain(|p| p.day == w.day);
    let mut theater_grants = BTreeMap::<(u16, String), f64>::new();
    for ((country, track), micro) in contribution {
        if micro == 0 {
            continue;
        }
        let Some(factor) = host.doctrine_mastery_gain_factor(w, CountryId(country), &track) else { continue };
        let at = w.experience.unit_mastery_daily.binary_search_by(|p| (p.country, p.track.as_str()).cmp(&(country, track.as_str())));
        let previous = at.ok().and_then(|i| w.experience.unit_mastery_daily.get(i)).map_or(0, |r| r.contribution_micro);
        let after = raw_unit_mastery_milli(w, host, previous.saturating_add(micro), w.day);
        let index =
            match w.experience.unit_mastery_daily.binary_search_by(|p| (p.country, p.track.as_str()).cmp(&(country, track.as_str()))) {
                Ok(index) => index,
                Err(index) => {
                    w.experience
                        .unit_mastery_daily
                        .insert(index, UnitMasteryDaily { day: w.day, country, track: track.clone(), ..Default::default() });
                    index
                }
            };
        let Some(row) = w.experience.unit_mastery_daily.get_mut(index) else { continue };
        let before = row.credited;
        row.contribution_micro = row.contribution_micro.saturating_add(micro);
        let after = after.max(before);
        row.credited = after;
        if after > before {
            let shared_before = cast::f64_to_u32((f64::from(before) * factor).round().clamp(0.0, f64::from(u32::MAX)));
            let shared_after = cast::f64_to_u32((f64::from(after) * factor).round().clamp(0.0, f64::from(u32::MAX)));
            host.add_doctrine_mastery(w, CountryId(country), &track, shared_after.saturating_sub(shared_before) as f64 / 1000.0);
            host.share_attache_unit_mastery(w, country, &track, shared_before, shared_after);
            for &(recipient, fraction) in shares.get(&(country, track.clone())).into_iter().flatten() {
                if !fraction.is_finite() || fraction <= 0.0 {
                    continue;
                }
                let delta = (shared_after - shared_before) as f64 * fraction;
                let total = theater_grants.entry((recipient, track.clone())).or_default();
                *total += delta;
            }
        }
    }
    for ((recipient, track), milli) in theater_grants {
        award_theater_mastery_transfer(w, host, recipient, &track, milli);
    }
}

pub fn add_unit_doctrine_mastery(w: &mut World, host: &dyn LandHost, owner: CountryId, track: &str, amount: f64) {
    if !amount.is_finite() || amount <= 0.0 || unit_mastery_rule(w, host, owner, track).is_none() {
        return;
    }
    let milli = cast::f64_to_u32((amount * 1000.0).round().clamp(0.0, f64::from(u32::MAX)));
    if milli == 0 {
        return;
    }
    let Some(factor) = host.doctrine_mastery_gain_factor(w, owner, track) else { return };
    let milli = cast::f64_to_u32((f64::from(milli) * factor).round().clamp(0.0, f64::from(u32::MAX)));
    host.add_doctrine_mastery(w, owner, track, milli as f64 / 1000.0);
    host.share_attache_unit_mastery(w, owner.raw(), track, 0, milli);
}

pub fn state_unit_mastery(w: &mut World, host: &dyn LandHost, b: &mut Bin) {
    b.vec(&mut w.experience.unit_mastery_daily);
    if b.is_err() {
        return;
    }
    if w.experience
        .unit_mastery_daily
        .windows(2)
        .any(|w| matches!(w, [a, b] if (a.country, a.track.as_str()) >= (b.country, b.track.as_str())))
        || w.experience.unit_mastery_daily.iter().any(|p| {
            p.day > w.day
                || p.country as usize >= w.st.n_countries
                || p.contribution_micro == 0
                || !w.st.doctrine_data.tracks.contains_key(&p.track)
                || p.credited != raw_unit_mastery_milli(w, host, p.contribution_micro, p.day)
        })
    {
        b.fail("invalid current-day unit mastery");
        return;
    }
    if !b.writing() {
        w.experience.unit_mastery_daily.retain(|p| p.day == w.day);
    }
}
