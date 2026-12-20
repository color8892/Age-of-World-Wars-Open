//! Production licenses: a country lets another build one of its equipment models. The licensee
//! counts the model among the equipment it can field, its lines of that equipment run slower,
//! and it pays the licensor civilian factories while the license is active. See
//! docs/equipment.md#production-licenses.
use crate::license_acceptance::holds_model_only_by_licence;
use crate::{Bin, CommandError, EconomyHost, EquipmentType, KINDS, World};
use aoww_types::CountryId;
use license_versions::{named_license_civs_paid, tick_production_licensing};
#[path = "license_versions.rs"]
pub mod license_versions;
pub use aoww_data::license_data::LicenseCatalog;
pub use license_versions::{
    LicenseAccess, LicenseImportSnapshot, LicenseRequest, LicenseSource, LicensedDerivative, NamedProductionLicense,
    PreparedProductionLicense, ProductionLicensingState,
};

pub use aoww_economy::equipment_market::ProductionLicense;

/// An active production license speeds only the technology directly enabling that model
/// (including chassis/hulls/airframes). Multiple licenses do not multiply the define bonus.
/// No production line is required; equipment families and module-only technologies do not match.
pub fn license_research_bonus(w: &World, country: CountryId, tech: u16) -> f32 {
    let Some(t) = w.st.tech.get(tech) else { return 0.0 };
    if w.alive.get(country.index()) != Some(&true) {
        return 0.0;
    }
    if w.commerce.equipment_market.licenses.iter().any(|l| {
        l.licensee == country
            && w.alive.get(l.licensor as usize) == Some(&true)
            && !w.wars.at_war(l.licensor, country.raw())
            && t.enables.contains(&l.equipment)
    }) || w.commerce.equipment_market.production_licensing.imports.iter().any(|l| {
        l.active
            && l.buyer == country
            && w.alive.get(l.seller as usize) == Some(&true)
            && !w.wars.at_war(l.seller, country.raw())
            && t.enables.iter().any(|e| e == l.snapshot.equipment())
    }) {
        w.st.defines.license_research_bonus
    } else {
        0.0
    }
}

/// `create_production_license`: `licensor` licenses model `equipment` (a model the game
/// defines) to `licensee`; a license of the same model is renewed with the new cost.
pub fn create_license(
    w: &mut World,
    host: &dyn crate::EconomyEquipmentHost,
    licensor: u16,
    licensee: u16,
    equipment: &str,
    cost_factor: f64,
) -> bool {
    let n = w.st.n_countries;
    if licensor == licensee
        || licensor as usize >= n
        || licensee as usize >= n
        || w.alive.get(licensor as usize).copied() != Some(true)
        || w.alive.get(licensee as usize).copied() != Some(true)
        || w.wars.at_war(licensor, licensee)
        || w.st.equipment.year_of(equipment).is_none()
        || (!w.st.license_catalog.is_empty() && !w.st.license_catalog.can_license(equipment))
        // Sub-licensing rule (docs/equipment.md#licence-acceptance-rule): a model the
        // licensor holds only by licence cannot be licensed onward, even by script.
        || holds_model_only_by_licence(w, CountryId(licensor), equipment)
    {
        return false;
    }
    // Both license representations store thousandths in u32. Invalid
    // script input must not silently become a different saved price or
    // overwrite the cost of a valid existing license.
    let Ok(cost_factor) = license_versions::checked_license_factor(cost_factor) else { return false };
    match license_index(w, licensor, licensee, equipment) {
        Ok(i) => {
            if let Some(lic) = w.commerce.equipment_market.licenses.get_mut(i) {
                lic.cost_factor = cost_factor;
            }
        }
        Err(i) => w
            .commerce
            .equipment_market
            .licenses
            .insert(i, ProductionLicense { licensor, licensee, equipment: equipment.to_owned(), cost_factor, since: w.day }),
    }
    host.refresh_template_combat_of(w, licensee);
    true
}

/// Remaining minimum active days for an ordinary cancellation by either party.
pub fn license_cancellation_remaining(w: &World, owner: CountryId, licensor: u16, licensee: u16, equipment: &str) -> Result<u32, String> {
    if owner.raw() != licensor && owner.raw() != licensee {
        return Err("only a party to the license may cancel it".into());
    }
    if w.alive.get(owner.index()) != Some(&true) {
        return Err("invalid country".into());
    }
    let i = license_index(w, licensor, licensee, equipment).map_err(|_| "production license not found")?;
    let since = w.commerce.equipment_market.licenses.get(i).map_or(w.day, |l| l.since);
    Ok(w.st.defines.license_min_active_days.saturating_sub(w.day.saturating_sub(since)))
}

/// Civilian factories one license costs its licensee: (`BASE_LICENSE_IC_COST` +
/// `LICENSE_IC_COST_YEAR_INCREASE` x years of the model after 1936) x `cost_factor`, scaled by
/// the licensee's general, family and equipment modifiers, plus the subject's
/// master-subject modifier when the two are related, rounded.
pub fn license_cost(w: &World, host: &dyn EconomyHost, l: &ProductionLicense) -> i64 {
    let d = &w.st.defines;
    let year = w.st.equipment.year_of(&l.equipment).unwrap_or(1936);
    let base = d.license_base_cost as f64 + d.license_cost_per_year as f64 * year.saturating_sub(1936) as f64;
    let Some(m) = w.countries.country_mods.get(l.licensee as usize) else { return 0 };
    let family = match w.st.equipment.kind_of(&l.equipment) {
        Some(EquipmentType::Tanks | EquipmentType::Motorized | EquipmentType::Mechanized) => m.license_armor_purchase_cost,
        Some(EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Transport | EquipmentType::Scout) => {
            m.license_air_purchase_cost
        }
        Some(EquipmentType::Train) | None => 0.0,
        Some(_) => m.license_infantry_purchase_cost,
    };
    let specific = license_equipment_mods(w, l.licensee as usize, &l.equipment);
    let subject = if w.diplomacy.subjects.overlord.get(l.licensee as usize).copied().flatten() == Some(l.licensor) {
        Some(l.licensee)
    } else if w.diplomacy.subjects.overlord.get(l.licensor as usize).copied().flatten() == Some(l.licensee) {
        Some(l.licensor)
    } else {
        None
    };
    let subject_cost = subject.map_or(0.0, |s| {
        w.countries.country_mods.get(s as usize).map_or(0.0, |cm| cm.license_subject_master_purchase_cost as f64)
            + crate::trade::subject_tier(w, s).map_or(0.0, |t| t.license_subject_master_purchase_cost)
    });
    let factor = (1.0
        + m.license_purchase_cost as f64
        + family as f64
        + host.relation_license_modifier(w, CountryId(l.licensee), CountryId(l.licensor), "license_purchase_cost").unwrap_or(0.0))
    .max(0.0)
        * (1.0 + specific.cost as f64).max(0.0)
        * (1.0 + subject_cost).max(0.0);
    aoww_types::cast::f64_to_i64((base * l.cost_factor as f64 / 1000.0 * factor).round().max(0.0))
}

/// `is_licensing_any_to = TAG`.
pub fn is_licensing_any_to(w: &World, licensor: u16, licensee: u16) -> bool {
    w.commerce.equipment_market.licenses.iter().any(|l| l.licensor == licensor && l.licensee == licensee)
        || w.commerce.equipment_market.production_licensing.imports.iter().any(|l| l.active && l.seller == licensor && l.buyer == licensee)
}

/// `is_licensing_to = { target archetype | equipment = { type } }`: a license of that model, or
/// of any model of that archetype.
pub fn is_licensing_to(w: &World, licensor: u16, licensee: u16, archetype: Option<&str>, equipment: Option<&str>) -> bool {
    w.commerce.equipment_market.licenses.iter().any(|l| {
        l.licensor == licensor
            && l.licensee == licensee
            && equipment.is_none_or(|e| l.equipment == e)
            && archetype.is_none_or(|a| w.st.equipment.archetype_of(&l.equipment) == Some(a))
    }) || w.commerce.equipment_market.production_licensing.imports.iter().any(|l| {
        l.active
            && l.seller == licensor
            && l.buyer == licensee
            && equipment.is_none_or(|e| l.snapshot.equipment() == e)
            && archetype.is_none_or(|a| w.st.license_catalog.archetype(l.snapshot.equipment()) == Some(a))
    })
}

pub fn try_cancel_license(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    licensor: u16,
    licensee: u16,
    equipment: &str,
) -> Result<(), CommandError> {
    let remaining = license_cancellation_remaining(w, owner, licensor, licensee, equipment).map_err(|reason| match reason.as_str() {
        "production license not found" => CommandError::not_found(reason),
        "invalid country" => CommandError::invalid(reason),
        _ => CommandError::forbidden(reason),
    })?;
    if remaining > 0 {
        return Err(CommandError::forbidden(format!("production license must remain active for {remaining} more day(s)")));
    }
    cancel_license(w, host, licensor, licensee, equipment);
    Ok(())
}

/// Civilian factories `c` pays for its licenses (the licensors earn them in `economy`).
pub fn license_civs_paid(w: &World, host: &dyn EconomyHost, c: u16) -> i64 {
    w.commerce.equipment_market.licenses.iter().filter(|l| l.licensee == c).map(|l| license_cost(w, host, l)).sum::<i64>()
        + named_license_civs_paid(w, host, CountryId(c))
}

fn license_index(w: &World, licensor: u16, licensee: u16, equipment: &str) -> Result<usize, usize> {
    w.commerce
        .equipment_market
        .licenses
        .binary_search_by(|l| (l.licensor, l.licensee, l.equipment.as_str()).cmp(&(licensor, licensee, equipment)))
}

/// Forced script/war/death cleanup; the licensee keeps what it made.
pub fn cancel_license(w: &mut World, host: &dyn crate::EconomyEquipmentHost, licensor: u16, licensee: u16, equipment: &str) -> bool {
    let Ok(i) = license_index(w, licensor, licensee, equipment) else { return false };
    w.commerce.equipment_market.licenses.remove(i);
    host.refresh_template_combat_of(w, licensee);
    true
}

/// Daily: a license ends when either side is gone or the two are at war.
pub fn tick_licenses(w: &mut World, host: &dyn EconomyHost) {
    tick_production_licensing(w);
    if w.commerce.equipment_market.licenses.is_empty() {
        return;
    }
    let ended: Vec<(u16, u16, String)> = w
        .commerce
        .equipment_market
        .licenses
        .iter()
        .filter(|l| {
            w.alive.get(l.licensor as usize).copied() != Some(true)
                || w.alive.get(l.licensee as usize).copied() != Some(true)
                || w.wars.at_war(l.licensor, l.licensee)
        })
        .map(|l| (l.licensor, l.licensee, l.equipment.clone()))
        .collect();
    for (a, b, e) in ended {
        cancel_license(w, host, a, b, &e);
    }
}

/// The equipment models a country can field: those its technologies enable, and those it
/// holds a license for.
pub fn enabled_equipment(w: &World, c: usize) -> std::collections::HashSet<&str> {
    let researched = w.research.researched.get(c).map_or(&[][..], |r| &r[..]);
    let mut enabled: std::collections::HashSet<&str> =
        w.st.tech.techs.iter().zip(researched).filter(|&(_, &done)| done).flat_map(|(t, _)| t.enables.iter().map(String::as_str)).collect();
    enabled.extend(w.commerce.equipment_market.licenses.iter().filter(|l| l.licensee as usize == c).map(|l| l.equipment.as_str()));
    // A named imported design authorizes its explicit local design ID,
    // not an anonymous category line or an unrelated base-model upgrade.
    enabled
}

fn license_equipment_mods(w: &World, c: usize, equipment: &str) -> aoww_data::modifiers::LicenseEquipmentMods {
    let index = match w.st.equipment.archetype_of(equipment) {
        Some("anti_tank_equipment") => Some(0),
        Some("artillery_equipment") => Some(1),
        Some("infantry_equipment") => Some(2),
        Some(a) if a == "light_tank_equipment" || a == "light_tank_chassis" => Some(3),
        _ => None,
    };
    index.and_then(|i| w.countries.country_mods.get(c)?.license_equipment.get(i).copied()).unwrap_or_default()
}

/// Original-model MIC license speed shared by land and train category lines.
/// The caller has already established that this is the selected foreign model.
fn original_license_model_speed(
    w: &World,
    host: &dyn EconomyHost,
    c: usize,
    l: &ProductionLicense,
    own: &std::collections::HashSet<&str>,
) -> f64 {
    let d = &w.st.defines;
    let archetype = w.st.equipment.archetype_of(&l.equipment).unwrap_or(l.equipment.as_str());
    let year = w.st.equipment.year_of(&l.equipment).unwrap_or(1936);
    let own_year = w.st.equipment.newest_enabled_year(archetype, own).unwrap_or(0);
    let years = year.saturating_sub(own_year.max(1936)).min(d.license_speed_max_years);
    let specific = license_equipment_mods(w, c, &l.equipment);
    let c_mods = w.countries.country_mods.get(c);
    let tech_factor = (1.0
        - c_mods.map_or(0.0, |m| m.license_tech_difference_speed as f64)
        - specific.tech_difference as f64
        - host.relation_license_modifier(w, CountryId(l.licensee), CountryId(l.licensor), "license_tech_difference_speed").unwrap_or(0.0))
    .max(0.0);
    let mut speed = d.license_base_speed as f64 + d.license_speed_per_year as f64 * years as f64 * tech_factor;
    if !aoww_world::same_faction(w, aoww_types::cast::to_u16(c), l.licensor) {
        speed += d.license_speed_not_faction as f64;
    }
    speed += c_mods.map_or(0.0, |m| m.license_production_speed as f64)
        + specific.speed as f64
        + host.relation_license_modifier(w, CountryId(l.licensee), CountryId(l.licensor), "license_production_speed").unwrap_or(0.0);
    (1.0 + speed).max(0.0)
}

/// Trains use a separate scalar inventory, but their factory line is MIC
/// and consumes the same native license speed rules. Do not alias any train
/// to a division stock slot or let this authorize aircraft/unknown kinds.
pub fn license_train_line_speed(w: &World, host: &dyn EconomyHost, c: usize) -> f64 {
    if !w
        .commerce
        .equipment_market
        .licenses
        .iter()
        .any(|l| l.licensee as usize == c && w.st.equipment.kind_of(&l.equipment) == Some(EquipmentType::Train))
    {
        return 1.0;
    }
    let own: std::collections::HashSet<&str> =
        w.st.tech
            .techs
            .iter()
            .zip(w.research.researched.get(c).map_or(&[][..], Vec::as_slice))
            .filter(|&(_, &done)| done)
            .flat_map(|(t, _)| t.enables.iter().map(String::as_str))
            .collect();
    let Ok(plan) = crate::equipment_designs::selected_anonymous_production_model(
        w,
        host,
        aoww_types::CountryId(aoww_types::cast::to_u16(c)),
        EquipmentType::Train,
    ) else {
        return 1.0;
    };
    if own.contains(plan.equipment.as_str()) {
        return 1.0;
    }
    w.commerce
        .equipment_market
        .licenses
        .iter()
        .find(|l| {
            l.licensee as usize == c && l.equipment == plan.equipment && w.st.equipment.kind_of(&l.equipment) == Some(EquipmentType::Train)
        })
        .map_or(1.0, |l| original_license_model_speed(w, host, c, l, &own))
}

/// Output factor of `c`'s category lines on each land slot: where a licensed model is newer
/// than the country's own best, its lines make that model at `LICENSE_EQUIPMENT_BASE_SPEED`
/// + `_TECH_SPEED_PER_YEAR` x years newer (at most `_MAX_YEARS`) + `_SPEED_NOT_FACTION` when
///   the licensor is outside its faction + `license_production_speed`. Several licenses on one
///   archetype: the exact representative selected for that category line.
pub fn license_line_speed(w: &World, host: &dyn EconomyHost, c: usize) -> [f64; KINDS] {
    let mut out = [1.0; KINDS];
    if !w.commerce.equipment_market.licenses.iter().any(|l| l.licensee as usize == c) {
        return out;
    }
    // A researched model remains domestic even if a license for the same ID exists.
    let own: std::collections::HashSet<&str> =
        w.st.tech
            .techs
            .iter()
            .zip(w.research.researched.get(c).map_or(&[][..], Vec::as_slice))
            .filter(|&(_, &done)| done)
            .flat_map(|(t, _)| t.enables.iter().map(String::as_str))
            .collect();
    for kind in EquipmentType::LAND {
        let Some(slot) = kind.stock_slot() else {
            continue;
        };
        let Ok(plan) = crate::equipment_designs::selected_anonymous_production_model(
            w,
            host,
            aoww_types::CountryId(aoww_types::cast::to_u16(c)),
            kind,
        ) else {
            continue;
        };
        if own.contains(plan.equipment.as_str()) {
            continue;
        }
        // Native defines describe the actual licensed equipment. Sharing
        // an inventory slot does not make a medium/heavy tank license a
        // license for this line's light chassis (or another role alias).
        if let Some(l) = w.commerce.equipment_market.licenses.iter().find(|l| l.licensee as usize == c && l.equipment == plan.equipment)
            && let Some(out_slot) = out.get_mut(slot)
        {
            *out_slot = original_license_model_speed(w, host, c, l, &own);
        }
    }
    out
}

/// The licenses, sorted by (licensor, licensee, equipment).
pub fn state_licenses(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_licenses_in(&mut econ, &read, b)
}

pub fn state_licenses_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.vec(&mut econ.commerce.equipment_market.licenses);
    if !b.writing() && !b.is_err() {
        let n = read.st.n_countries;
        let bad = econ
            .commerce
            .equipment_market
            .licenses
            .windows(2)
            .any(|p| matches!(p, [a, b] if (a.licensor, a.licensee, &a.equipment) >= (b.licensor, b.licensee, &b.equipment)))
            || econ.commerce.equipment_market.licenses.iter().any(|l| {
                l.licensor == l.licensee
                    || l.licensor as usize >= n
                    || l.licensee as usize >= n
                    || read.st.equipment.year_of(&l.equipment).is_none()
            });
        if bad {
            b.fail("invalid production license");
        }
    }
}
