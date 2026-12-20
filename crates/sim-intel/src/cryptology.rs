//! Daily cipher work uses agency upgrade modifiers and NOperatives strength.
use crate::IntelCommandError;
use crate::world_view::{IntelMut, IntelRead};
use aoww_types::CountryId;
use aoww_world::World;
pub use aoww_world::state::cryptology::CipherProgress;
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CipherAction {
    Start,
    Stop,
    Activate,
}

impl CipherAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Activate => "activate",
        }
    }
}

/// Pure current cipher completion. A modern target record takes priority;
/// legacy ratios are consulted only when that record is absent.
/// Script target/scope resolution retains responsibility for Unknown.
pub fn cipher_fully_decrypted(w: &World, owner: CountryId, target: u16) -> bool {
    if owner.index() >= w.st.n_countries || target as usize >= w.st.n_countries {
        return false;
    }
    let limit = cipher_strength(w, target).saturating_mul(2);
    w.people.agency.get(owner.index()).and_then(Option::as_ref).is_some_and(|a| {
        a.ciphers
            .iter()
            .find(|p| p.target == target)
            .map_or_else(|| a.decryption.iter().any(|&(t, ratio)| t == target && ratio >= 1000), |p| limit > 0 && p.points >= limit)
    })
}

pub fn agency_modifier(w: &World, owner: CountryId, key: &str) -> f32 {
    let ideas: f32 = w
        .politics
        .ideas
        .get(owner.index())
        .into_iter()
        .flatten()
        .filter_map(|id| w.st.idea_data.ideas.get(id))
        .map(|idea| idea.modifiers.get(key).copied().unwrap_or(0.0))
        .sum();
    ideas
        + w.people.agency.get(owner.index()).and_then(Option::as_ref).filter(|a| a.created).map_or(0.0, |a| {
            a.upgrades
                .iter()
                .filter_map(|&(id, levels)| {
                    w.st.intel_data
                        .upgrades
                        .get(id as usize)
                        .map(|u| u.level_modifiers.iter().take(levels as usize).map(|m| m.get(key).copied().unwrap_or(0.0)).sum::<f32>())
                })
                .sum()
        })
}

pub fn cipher_strength(w: &World, target: u16) -> u64 {
    let levels = aoww_types::cast::f32_to_u64(agency_modifier(w, CountryId(target), "crypto_strength").max(0.0));
    let strength = w.st.defines.crypto_base_strength as u64 + levels * w.st.defines.crypto_strength_per_level as u64;
    // Engine rule (docs/country.md#detection-modifiers): `encryption_factor`
    // scales the strength other countries must break.
    let factor = w.countries.country_mods.get(target as usize).map_or(0.0, |m| m.encryption_factor as f64);
    if factor == 0.0 {
        strength
    } else {
        aoww_types::cast::f64_to_u64((strength as f64 * (1.0 + factor).max(0.0)).round().min(u64::MAX as f64))
    }
}

pub fn add_cipher_points(w: &mut World, owner: CountryId, target: u16, points: f64) {
    if owner == target || !points.is_finite() || points <= 0.0 || w.alive.get(target as usize) != Some(&true) {
        return;
    }
    let limit = cipher_strength(w, target).saturating_mul(2);
    let Some(a) = w.people.agency.get_mut(owner.index()).and_then(Option::as_mut) else {
        return;
    };
    let p = match a.ciphers.iter_mut().find(|p| p.target == target) {
        Some(p) => p,
        None => {
            a.ciphers.push(CipherProgress { target, ..Default::default() });
            let Some(p) = a.ciphers.last_mut() else {
                return;
            };
            p
        }
    };
    p.points = p.points.saturating_add(aoww_types::cast::f64_to_u64((points * 2.0).round())).min(limit);
}

pub fn can_cipher_command(w: &World, owner: CountryId, target: u16, action: &str) -> Result<(), IntelCommandError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(IntelCommandError::forbidden("agency required"));
    }
    if owner == target || w.alive.get(target as usize) != Some(&true) {
        return Err(IntelCommandError::forbidden("cipher target must be a living foreign country"));
    }
    if agency_modifier(w, owner, "crypto_department_enabled") <= 0.0 {
        return Err(IntelCommandError::forbidden("cryptology department upgrade required"));
    }
    let agency = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .filter(|a| a.created)
        .ok_or(IntelCommandError::forbidden("agency required"))?;
    let progress = agency.ciphers.iter().find(|p| p.target == target);
    match action {
        "start" => Ok(()),
        "stop" if progress.is_some() => Ok(()),
        "stop" => Err(IntelCommandError::conflict("no cipher progress for this country")),
        "activate" if progress.is_some_and(|p| p.active_days == 0 && p.points >= cipher_strength(w, target).saturating_mul(2)) => Ok(()),
        "activate" => Err(IntelCommandError::invalid("cipher must be fully broken and not already active")),
        _ => Err(IntelCommandError::invalid("cipher action must be start, stop, or activate")),
    }
}

pub fn cipher_command(w: &mut World, owner: CountryId, target: u16, action: &str) -> Result<(), IntelCommandError> {
    can_cipher_command(w, owner, target, action)?;
    let threshold = cipher_strength(w, target).saturating_mul(2);
    let days = w.st.defines.crypto_active_days;
    let a = w.people.agency.get_mut(owner.index()).and_then(Option::as_mut).ok_or(IntelCommandError::forbidden("agency required"))?;
    let p = match a.ciphers.iter_mut().find(|p| p.target == target) {
        Some(p) => p,
        None if action == "start" => {
            a.ciphers.push(CipherProgress { target, ..Default::default() });
            a.ciphers.last_mut().ok_or(IntelCommandError::conflict("no cipher progress for this country"))?
        }
        None => return Err(IntelCommandError::conflict("no cipher progress for this country")),
    };
    match action {
        "start" => {
            p.working = true;
        }
        "stop" => {
            p.working = false;
        }
        "activate" => {
            if p.active_days > 0 || p.points < threshold {
                return Err(IntelCommandError::invalid("cipher must be fully broken and not already active"));
            }
            p.active_days = days;
            p.working = false;
        }
        _ => return Err(IntelCommandError::invalid("cipher action must be start, stop, or activate")),
    }
    Ok(())
}

/// Upgrade-only raw sources; country ideas are collected by the country
/// provider rather than counted again through agency_modifier.
pub fn agency_starting_compliance_raw(w: &World, owner: CountryId) -> Result<i64, String> {
    use aoww_data::modifiers::FixedModifiers;
    const KEY: &str = "starting_compliance";
    let c = owner.index();
    if c >= w.st.n_countries {
        return Err("invalid agency starting compliance country".into());
    }
    let Some(agency) = w.people.agency.get(c).ok_or("invalid agency dimension")?.as_ref().filter(|agency| agency.created) else {
        return Ok(0);
    };
    let empty = FixedModifiers::default();
    let mut total = FixedModifiers::default();
    for &(id, levels) in &agency.upgrades {
        let upgrade = w.st.intel_data.upgrades.get(id as usize).ok_or("unknown completed agency upgrade")?;
        // Match the existing cumulative take(levels), including levels
        // with a retained raw expression but no numeric legacy entry.
        let count = (levels as usize).min(upgrade.level_modifiers.len().max(upgrade.level_native_modifiers.len()));
        for level in 0..count {
            let raw = upgrade.level_native_modifiers.get(level).unwrap_or(&empty);
            if raw.get(KEY).is_none() && upgrade.level_modifiers.get(level).is_some_and(|m| m.contains_key(KEY)) {
                return Err("agency starting_compliance source lacks raw provenance".into());
            }
            total.accumulate_scaled(raw, 100_000);
            if total.get(KEY) == Some(None) {
                return Err("unresolved or overflowing agency starting_compliance source".into());
            }
        }
    }
    total.get(KEY).unwrap_or(Some(0)).ok_or_else(|| "unresolved agency starting_compliance total".into())
}

pub fn tick_ciphers(w: &mut World) {
    if !w.people.agency.iter().any(|a| a.as_ref().is_some_and(|a| a.created && !a.ciphers.is_empty())) {
        return;
    }
    let mut strengths: Vec<Option<u64>> = vec![None; w.st.n_countries];
    let mut powers: Vec<Option<u64>> = vec![None; w.people.agency.len()];
    for (c, agency) in w.people.agency.iter().enumerate() {
        let Some(a) = agency.as_ref().filter(|a| a.created && !a.ciphers.is_empty()) else {
            continue;
        };
        let val = aoww_types::cast::f32_to_u64(
            (agency_modifier(w, CountryId(aoww_types::cast::to_u16(c)), "decryption_power")
                * (1.0
                    + agency_modifier(w, CountryId(aoww_types::cast::to_u16(c)), "decryption_factor")
                    + agency_modifier(w, CountryId(aoww_types::cast::to_u16(c)), "decryption_power_factor"))
                .max(0.0))
            .max(0.0)
            .round(),
        );
        if let Some(slot) = powers.get_mut(c) {
            *slot = Some(val);
        }
        for p in &a.ciphers {
            if w.alive.get(p.target as usize) == Some(&true)
                && let Some(slot) = strengths.get_mut(p.target as usize)
                && slot.is_none()
            {
                *slot = Some(cipher_strength(w, p.target).saturating_mul(2));
            }
        }
    }
    let (mut m, r) = crate::world_view::split(w);
    advance_cipher_points_in(&mut m, &r, &powers, &strengths);
}

/// Cipher progress for every created agency, from the decryption powers and target strengths of this tick.
fn advance_cipher_points_in(m: &mut IntelMut, r: &IntelRead, powers: &[Option<u64>], strengths: &[Option<u64>]) {
    for (c, agency) in m.agency.iter_mut().enumerate() {
        let Some(a) = agency.as_mut().filter(|a| a.created && !a.ciphers.is_empty()) else {
            continue;
        };
        let power = powers.get(c).copied().flatten().unwrap_or(0);
        for p in &mut a.ciphers {
            if r.alive.get(p.target as usize) != Some(&true) {
                p.working = false;
                p.active_days = 0;
                continue;
            }
            let threshold = strengths.get(p.target as usize).copied().flatten().unwrap_or(0);
            // Cipher capture operations are represented by the legacy ratio.
            if let Some((_, ratio)) = a.decryption.iter().find(|(t, _)| *t == p.target)
                && *ratio > p.last_ratio
            {
                p.points = p.points.saturating_add(threshold.saturating_mul((*ratio - p.last_ratio) as u64) / 1000).min(threshold);
            }
            if p.active_days > 0 {
                p.active_days -= 1;
                if p.active_days == 0 {
                    p.points = threshold / 2;
                    if let Some((_, ratio)) = a.decryption.iter_mut().find(|(t, _)| *t == p.target) {
                        *ratio = 500;
                    }
                }
            } else if p.working {
                let multiplier = if r.wars.at_war(aoww_types::cast::to_u16(c), p.target) { 2 } else { 1 };
                p.points = p.points.saturating_add(power.saturating_mul(multiplier)).min(threshold);
            }
            let ratio = aoww_types::cast::to_u16(p.points.min(threshold) * 1000 / threshold.max(1));
            p.last_ratio = ratio;
            match a.decryption.iter_mut().find(|(t, _)| *t == p.target) {
                Some((_, v)) => *v = ratio,
                None => a.decryption.push((p.target, ratio)),
            }
        }
    }
}
