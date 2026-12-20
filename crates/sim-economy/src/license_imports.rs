//! Atomic import of a frozen licensed design through the normal stable ID namespaces.
use super::{LicenseImportSnapshot, LicenseSource, World};
use crate::equipment_bonuses::equipment_reward_snapshot;
use crate::equipment_designs::equipment_designs_valid;
use crate::{CommandError, CountryId, EconomyHost};
pub fn reply_named_production_license(
    w: &mut World,
    host: &dyn EconomyHost,
    seller: CountryId,
    request: u64,
    accept: bool,
) -> Result<Option<(u64, u32)>, CommandError> {
    let mut next = w.clone();
    let Some(prepared) = crate::licenses::license_versions::prepare_named_license_reply(&mut next, host, seller, request, accept)? else {
        *w = next;
        return Ok(None);
    };
    let buyer = prepared.request.buyer;
    let c = buyer as usize;
    let local_id = if let Some(id) = prepared.existing_import {
        id
    } else {
        let source_name = match &prepared.snapshot {
            LicenseImportSnapshot::Equipment { design, .. } => &design.name,
            LicenseImportSnapshot::Naval { design } => &design.name,
        };
        let seller_tag = next.st.tags.get(seller.index()).map(String::as_str).unwrap_or("?");
        let name = format!("{} ({} license {})", source_name, seller_tag, request);
        match &prepared.snapshot {
            LicenseImportSnapshot::Equipment { design, aircraft } => {
                let id = next.equipment.next_design_id;
                next.equipment.next_design_id = id.checked_add(1).ok_or(CommandError::invalid("design id overflow"))?;
                let version = next
                    .equipment
                    .equipment_designs
                    .get(c)
                    .ok_or(CommandError::invalid("invalid license buyer"))?
                    .iter()
                    .filter(|d| !d.retired && d.plan.equipment == design.plan.equipment)
                    .map(|d| d.version)
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or(CommandError::invalid("design version overflow"))?;
                let mut local = design.as_ref().clone();
                local.id = id;
                local.version = version;
                local.name = name;
                local.ready = true;
                local.allow_without_tech = true;
                local.retired = false;
                local.obsolete = false;
                local.mark_older = false;
                let categories = aircraft.as_ref().map(|p| p.types.as_slice()).unwrap_or(&[]);
                local.equipment_rewards = equipment_reward_snapshot(
                    &next,
                    host,
                    CountryId(buyer),
                    &local.plan.equipment,
                    categories,
                    Some(&design.equipment_rewards),
                    false,
                );
                if let Some(designs) = next.equipment.equipment_designs.get_mut(c) {
                    designs.push(local);
                }
                if let Some(profile) = aircraft {
                    let mut profile = profile.clone();
                    profile.design = id;
                    profile.parent = 0;
                    profile.xp_paid = 0;
                    let at = next.air.air_service.aircraft_design_profiles.binary_search_by_key(&id, |p| p.design).unwrap_or_else(|i| i);
                    next.air.air_service.aircraft_design_profiles.insert(at, profile);
                }
                id
            }
            LicenseImportSnapshot::Naval { design } => {
                let LicenseSource::Naval { hull, version } =
                    prepared.request.source.as_ref().ok_or(CommandError::invalid("missing naval license source"))?
                else {
                    return Err(CommandError::invalid("invalid naval license source"));
                };
                let (resolved, _) =
                    host.frozen_naval_design_snapshot(&next, seller.raw(), hull, version.as_deref()).map_err(CommandError::invalid)?;
                host.import_licensed_naval_design(&mut next, CountryId(buyer), &name, &resolved, &design.snapshot)?
            }
        }
    };
    let id = crate::licenses::license_versions::commit_named_license_import(&mut next, host, prepared, local_id)?;
    if !crate::licenses::license_versions::production_licensing_valid(&next)
        || !equipment_designs_valid(&next, host)
        || !host.aircraft_design_profiles_valid(&next)
    {
        return Err(CommandError::forbidden("licensed import failed physical design validation"));
    }
    *w = next;
    Ok(Some((id, local_id)))
}

pub fn reset_production_licensing(w: &mut World, country: CountryId) {
    let (mut econ, _) = crate::world_view::split(w);
    reset_production_licensing_in(&mut econ, country)
}

pub fn reset_production_licensing_in(econ: &mut crate::world_view::EconomyMut<'_>, country: CountryId) {
    econ.commerce.equipment_market.production_licensing.access.retain(|a| a.buyer != country && a.seller != country);
    econ.commerce.equipment_market.production_licensing.requests.retain(|r| r.buyer != country && r.seller != country);
    for l in &mut econ.commerce.equipment_market.production_licensing.imports {
        if l.buyer == country || l.seller == country {
            l.active = false;
        }
    }
    // Keep the immutable records: foreign service equipment may still refer to these IDs.
}
