//! Directed diplomatic production access and immutable imported model licenses (v139).
use super::license_equipment_mods;
use crate::equipment_designs::EquipmentDesign;
use crate::license_acceptance::holds_model_only_by_licence;
use crate::{Bin, CommandError, EconomyHost, EquipmentType, World};
pub use aoww_economy::equipment_market::{
    LicenseAccess, LicenseImportSnapshot, LicenseRequest, LicenseSource, LicensedDerivative, NamedProductionLicense,
    PreparedProductionLicense, ProductionLicensingState,
};
use aoww_economy::naval_designs::{NavalDesign, NavalEquipmentSnapshot};
use aoww_types::{CountryId, Pairs};
use std::collections::BTreeSet;

/// Sub-licensing rule (engine rule, docs/equipment.md#licence-acceptance-rule).
pub const ONWARD_LICENSING: &str = "a production license does not grant onward licensing rights";

/// Diplomatic licensing restrictions from the native `allow_licensing`
/// game rule. Script grants keep their explicit access-bypass semantics.
pub fn can_request_production_license(w: &World, buyer: CountryId, seller: CountryId) -> Result<(), CommandError> {
    can_request_production_license_in(&crate::world_view::read(w), buyer, seller)
}

/// [`can_request_production_license`] over the Core state the economy reads.
pub fn can_request_production_license_in(
    read: &crate::world_view::EconomyRead<'_>,
    buyer: CountryId,
    seller: CountryId,
) -> Result<(), CommandError> {
    license_parties_in(read, buyer, seller)?;
    match read.game_rule("allow_licensing").unwrap_or("FREE") {
        "FREE" => Ok(()),
        "BLOCKED" => Err(CommandError::forbidden("production licensing blocked by game rule")),
        "SAME_IDEOLOGY" if read.ideology.get(buyer.index()) != read.ideology.get(seller.index()) => {
            Err(CommandError::forbidden("production licensing requires the same ideology"))
        }
        "SAME_IDEOLOGY" => Ok(()),
        "SAME_FACTION" if !read.same_faction(buyer.raw(), seller.raw()) => {
            Err(CommandError::forbidden("production licensing requires the same faction"))
        }
        "SAME_FACTION" => Ok(()),
        _ => Err(CommandError::forbidden("unsupported production licensing game-rule option")),
    }
}
pub fn has_license_access(w: &World, buyer: CountryId, seller: CountryId) -> bool {
    has_license_access_of(&w.commerce.equipment_market.production_licensing, buyer, seller)
}

/// [`has_license_access`] over the production licensing state alone.
pub fn has_license_access_of(licensing: &ProductionLicensingState, buyer: CountryId, seller: CountryId) -> bool {
    let key = (seller.raw(), buyer.raw());
    licensing.access.binary_search_by_key(&key, |a| (a.seller, a.buyer)).is_ok()
}
pub fn request_license_access(w: &mut World, buyer: CountryId, seller: CountryId) -> Result<u64, CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    request_license_access_in(&mut econ, &read, buyer, seller)
}

/// [`request_license_access`] over the economy's state and the Core state it reads.
pub fn request_license_access_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    buyer: CountryId,
    seller: CountryId,
) -> Result<u64, CommandError> {
    can_request_production_license_in(read, buyer, seller)?;
    if has_license_access_of(&econ.commerce.equipment_market.production_licensing, buyer, seller) {
        return Err(CommandError::conflict("production license access already granted"));
    }
    insert_license_request_in(econ, LicenseRequest { buyer: buyer.raw(), seller: seller.raw(), day: read.day, ..Default::default() })
}
pub fn reply_license_access(w: &mut World, seller: CountryId, request: u64, accept: bool) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    reply_license_access_in(&mut econ, &read, seller, request, accept)
}

/// [`reply_license_access`] over the economy's state and the Core state it reads.
pub fn reply_license_access_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    seller: CountryId,
    request: u64,
    accept: bool,
) -> Result<(), CommandError> {
    let seller = seller.raw();
    let licensing = &mut econ.commerce.equipment_market.production_licensing;
    let i =
        licensing.requests.binary_search_by_key(&request, |r| r.id).map_err(|_| CommandError::not_found("production access request"))?;
    let r = licensing.requests.get(i).ok_or_else(|| CommandError::not_found("production access request"))?;
    if r.seller != seller || r.source.is_some() {
        return Err(CommandError::forbidden("only the requested licensor may answer this access request"));
    }
    if accept {
        can_request_production_license_in(read, CountryId(r.buyer), CountryId(seller))?;
        if let Err(i) = licensing.access.binary_search_by_key(&(seller, r.buyer), |a| (a.seller, a.buyer)) {
            licensing.access.insert(i, LicenseAccess { seller, buyer: r.buyer });
        }
    }
    licensing.requests.remove(i);
    Ok(())
}
pub fn revoke_license_access(w: &mut World, seller: CountryId, buyer: CountryId) -> Result<(), CommandError> {
    let (mut econ, _) = crate::world_view::split(w);
    revoke_license_access_in(&mut econ, seller, buyer)
}

pub fn revoke_license_access_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    seller: CountryId,
    buyer: CountryId,
) -> Result<(), CommandError> {
    let seller = seller.raw();
    let buyer = buyer.raw();
    let i = econ
        .commerce
        .equipment_market
        .production_licensing
        .access
        .binary_search_by_key(&(seller, buyer), |a| (a.seller, a.buyer))
        .map_err(|_| CommandError::not_found("production license access"))?;
    econ.commerce.equipment_market.production_licensing.access.remove(i);
    econ.commerce.equipment_market.production_licensing.requests.retain(|r| r.seller != seller || r.buyer != buyer);
    Ok(())
}
pub(super) fn checked_license_factor(cost_factor: f64) -> Result<u32, CommandError> {
    if !cost_factor.is_finite() || cost_factor < 0.0 || cost_factor * 1000.0 > u32::MAX as f64 {
        return Err(CommandError::invalid("invalid production license cost factor"));
    }
    Ok(aoww_types::cast::f64_to_u32((cost_factor * 1000.0).round()))
}
pub fn freeze_license_source(
    w: &World,
    host: &dyn EconomyHost,
    seller: CountryId,
    source: &LicenseSource,
) -> Result<LicenseImportSnapshot, CommandError> {
    let seller = seller.raw();
    if w.alive.get(seller as usize) != Some(&true) {
        return Err(CommandError::invalid("invalid production license seller"));
    }
    let snapshot = match source {
        LicenseSource::Equipment { design: id } => {
            let design = crate::equipment_designs::equipment_design(w, aoww_types::CountryId(seller), *id)
                .ok_or(CommandError::invalid("unknown seller equipment design"))?;
            if licensed_origin(w, CountryId(seller), *id, false).is_some()
                || (!design.allow_without_tech && holds_model_only_by_licence(w, CountryId(seller), &design.plan.equipment))
            {
                return Err(CommandError::forbidden(ONWARD_LICENSING));
            }
            if design.obsolete
                || !design.plan.complete
                || !crate::equipment_designs::design_technology_ready(w, host, aoww_types::CountryId(seller), design)
            {
                return Err(CommandError::forbidden("seller design unavailable for production license"));
            }
            LicenseImportSnapshot::Equipment {
                design: Box::new(design.clone()),
                aircraft: aoww_world::shared_reads::aircraft_design_profile(&w.air.air_service.aircraft_design_profiles, *id).cloned(),
            }
        }
        LicenseSource::BaseEquipment { equipment } => {
            if holds_model_only_by_licence(w, CountryId(seller), equipment) {
                return Err(CommandError::forbidden(ONWARD_LICENSING));
            }
            if !crate::equipment_designs::design_type_unlocked(w, aoww_types::CountryId(seller), equipment) {
                return Err(CommandError::invalid("seller has not researched the equipment model"));
            }
            let plan =
                w.st.equipment.resolve_design(equipment, None, &Default::default(), &Default::default()).map_err(CommandError::invalid)?;
            if !plan.complete {
                return Err(CommandError::forbidden("base model needs a complete named design"));
            }
            LicenseImportSnapshot::Equipment {
                design: Box::new(EquipmentDesign {
                    name: equipment.clone(),
                    plan,
                    kind: w.st.equipment.kind_of(equipment),
                    ready: true,
                    ..Default::default()
                }),
                aircraft: None,
            }
        }
        LicenseSource::Naval { hull, version } => {
            if version.is_none() && holds_model_only_by_licence(w, CountryId(seller), hull) {
                return Err(CommandError::forbidden(ONWARD_LICENSING));
            }
            host.validate_naval_production_design(w, CountryId(seller), hull, version.as_deref())?;
            let (resolved, snapshot) =
                host.frozen_naval_design_snapshot(w, seller, hull, version.as_deref()).map_err(CommandError::invalid)?;
            if resolved.dangling_variant.is_some() {
                return Err(CommandError::invalid("unknown naval license version"));
            }
            let player = version
                .as_ref()
                .and_then(|v| w.naval.designs.get(seller as usize).and_then(|ds| ds.iter().find(|d| d.hull == *hull && d.name == *v)));
            let history = version.as_ref().and_then(|v| {
                w.naval
                    .historical_designs
                    .get(seller as usize)
                    .and_then(|ds| ds.iter().rev().find(|d| !d.pending && d.hull == *hull && d.name == *v))
            });
            let own_starting_variant = version.is_some()
                && w.naval.runtime.ships().any(|s| s.owner == CountryId(seller) && s.hull == *hull && s.variant == resolved.variant);
            if player.is_some_and(|d| licensed_origin(w, CountryId(seller), d.id, true).is_some())
                || (!own_starting_variant && holds_model_only_by_licence(w, CountryId(seller), hull))
            {
                return Err(CommandError::forbidden(ONWARD_LICENSING));
            }
            if player.is_some_and(|d| d.retired || d.obsolete) {
                return Err(CommandError::forbidden("seller naval design unavailable for production license"));
            }
            if history.is_some_and(|d| d.retired || d.obsolete) {
                return Err(CommandError::forbidden("seller historical naval version unavailable for production license"));
            }
            LicenseImportSnapshot::Naval {
                design: NavalDesign {
                    id: player.map(|d| d.id).or_else(|| history.map(|d| d.version)).unwrap_or(0),
                    hull: hull.clone(),
                    name: version.clone().unwrap_or_else(|| hull.clone()),
                    name_group: resolved.name_group,
                    modules: resolved.modules,
                    upgrades: resolved.upgrades,
                    snapshot,
                    ..Default::default()
                },
            }
        }
    };
    if !w.st.license_catalog.can_license(snapshot.equipment()) {
        return Err(CommandError::forbidden("equipment model cannot be licensed"));
    }
    if matches!(&snapshot, LicenseImportSnapshot::Equipment { design, .. } if design.kind.is_none()) {
        return Err(CommandError::forbidden("equipment is outside supported named production"));
    }
    Ok(snapshot)
}
pub fn request_named_production_license(
    w: &mut World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    source: LicenseSource,
    cost_factor: f64,
) -> Result<u64, CommandError> {
    can_request_production_license(w, buyer, seller)?;
    if !has_license_access(w, buyer, seller) {
        return Err(CommandError::forbidden("negotiate production access before requesting a model"));
    }
    let cost_factor = checked_license_factor(cost_factor)?;
    let source_epoch = freeze_license_source(w, host, seller, &source)?.epoch().map_err(CommandError::invalid)?;
    insert_license_request(
        w,
        LicenseRequest {
            buyer: buyer.raw(),
            seller: seller.raw(),
            source: Some(source),
            source_epoch,
            cost_factor,
            day: w.day,
            ..Default::default()
        },
    )
}
pub fn cancel_named_production_license(w: &mut World, owner: CountryId, id: u64) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    cancel_named_production_license_in(&mut econ, &read, owner, id)
}

pub fn cancel_named_production_license_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    id: u64,
) -> Result<(), CommandError> {
    let owner = owner.raw();
    let l = econ
        .commerce
        .equipment_market
        .production_licensing
        .imports
        .iter_mut()
        .find(|l| l.id == id && l.active)
        .ok_or(CommandError::not_found("active production license"))?;
    if owner != l.buyer && owner != l.seller {
        return Err(CommandError::forbidden("only a license party may cancel it"));
    }
    let remaining = read.st.defines.license_min_active_days.saturating_sub(read.day.saturating_sub(l.since));
    if remaining != 0 {
        return Err(CommandError::forbidden(format!("production license must remain active for {remaining} more day(s)")));
    }
    l.active = false;
    Ok(())
}
pub fn named_license_cost(w: &World, host: &dyn EconomyHost, l: &NamedProductionLicense) -> i64 {
    if !l.active {
        return 0;
    }
    let equipment = l.snapshot.equipment();
    let year = w.st.license_catalog.year(equipment).unwrap_or(1936);
    let m = w.countries.country_mods.get(l.buyer as usize).copied().unwrap_or_default();
    let d = &w.st.defines;
    let family = match &l.snapshot {
        LicenseImportSnapshot::Naval { .. } => m.license_naval_purchase_cost,
        LicenseImportSnapshot::Equipment { design, .. } => match design.kind {
            Some(EquipmentType::Tanks | EquipmentType::Motorized | EquipmentType::Mechanized) => m.license_armor_purchase_cost,
            Some(EquipmentType::Fighter | EquipmentType::Cas | EquipmentType::Bomber | EquipmentType::Transport | EquipmentType::Scout) => {
                m.license_air_purchase_cost
            }
            Some(EquipmentType::Train) | None => 0.0,
            Some(_) => m.license_infantry_purchase_cost,
        },
    };
    let specific = license_equipment_mods(w, l.buyer as usize, equipment);
    let subject = if w.diplomacy.subjects.overlord.get(l.buyer as usize).copied().flatten() == Some(l.seller) {
        Some(l.buyer)
    } else if w.diplomacy.subjects.overlord.get(l.seller as usize).copied().flatten() == Some(l.buyer) {
        Some(l.seller)
    } else {
        None
    };
    let subject_cost = subject.map_or(0.0, |s| {
        w.countries.country_mods.get(s as usize).map_or(0.0, |m| f64::from(m.license_subject_master_purchase_cost))
            + crate::trade::subject_tier(w, s).map_or(0.0, |t| t.license_subject_master_purchase_cost)
    });
    aoww_types::cast::f64_to_i64(
        ((d.license_base_cost as f64 + d.license_cost_per_year as f64 * year.saturating_sub(1936) as f64) * l.cost_factor as f64 / 1000.0
            * (1.0
                + m.license_purchase_cost as f64
                + family as f64
                + host.relation_license_modifier(w, CountryId(l.buyer), CountryId(l.seller), "license_purchase_cost").unwrap_or(0.0))
            .max(0.0)
            * (1.0 + specific.cost as f64).max(0.0)
            * (1.0 + subject_cost).max(0.0))
        .round()
        .max(0.0),
    )
}

pub fn resolve_license_equipment_selector(
    w: &World,
    host: &dyn EconomyHost,
    seller: CountryId,
    equipment: &str,
    version: Option<u32>,
    name: Option<&str>,
) -> Result<LicenseSource, CommandError> {
    if w.st.naval_catalog.is_warship_hull(equipment) {
        return Ok(LicenseSource::Naval {
            hull: equipment.into(),
            version: host.resolve_naval_license_version(w, seller, equipment, version, name)?,
        });
    }
    if !w.st.license_catalog.can_license(equipment) {
        return Err(CommandError::forbidden("equipment model cannot be licensed"));
    }
    if name.is_none() && version.unwrap_or(0) == 0 {
        return Ok(LicenseSource::BaseEquipment { equipment: equipment.into() });
    }
    let designs = w.equipment.equipment_designs.get(seller.index()).ok_or(CommandError::invalid("invalid license source country"))?;
    let mut matches = designs.iter().filter(|d| {
        !d.retired && d.plan.equipment == equipment && version.is_none_or(|v| d.version == v) && name.is_none_or(|n| d.name == n)
    });
    let d = matches.next().ok_or(CommandError::not_found("requested equipment version"))?;
    if matches.next().is_some() {
        return Err(CommandError::conflict("ambiguous equipment license version"));
    }
    Ok(LicenseSource::Equipment { design: d.id })
}

/// Original `new_prioritised=yes` ignores numeric version while preserving
/// an explicit version_name. This is a script selector, not an AI choice.
pub fn resolve_script_license_equipment_selector(
    w: &World,
    host: &dyn EconomyHost,
    seller: CountryId,
    equipment: &str,
    version: Option<u32>,
    name: Option<&str>,
    new_prioritised: bool,
) -> Result<LicenseSource, CommandError> {
    if !new_prioritised {
        return resolve_license_equipment_selector(w, host, seller, equipment, version, name);
    }
    if let Some(name) = name {
        return resolve_license_equipment_selector(w, host, seller, equipment, None, Some(name));
    }
    if !w.st.license_catalog.can_license(equipment) {
        return Err(CommandError::forbidden("equipment model cannot be licensed"));
    }
    if w.st.naval_catalog.is_warship_hull(equipment) {
        // Player variants are created after the loaded historical catalog.
        let name = w
            .naval
            .designs
            .get(seller.index())
            .and_then(|v| v.iter().rev().find(|d| !d.retired && d.hull == equipment))
            .map(|d| d.name.clone())
            .or_else(|| {
                w.naval
                    .historical_designs
                    .get(seller.index())
                    .and_then(|v| v.iter().filter(|d| !d.retired && !d.pending && d.hull == equipment).max_by_key(|d| d.version))
                    .map(|d| d.name.clone())
            });
        return resolve_license_equipment_selector(w, host, seller, equipment, None, name.as_deref());
    }
    let designs = w.equipment.equipment_designs.get(seller.index()).ok_or(CommandError::invalid("invalid license source country"))?;
    let latest = designs.iter().filter(|d| !d.retired && d.plan.equipment == equipment).max_by_key(|d| d.version);
    let Some(latest) = latest else { return resolve_license_equipment_selector(w, host, seller, equipment, None, None) };
    resolve_license_equipment_selector(w, host, seller, equipment, Some(latest.version), None)
}

pub fn prepare_named_license_reply(
    w: &mut World,
    host: &dyn EconomyHost,
    seller: CountryId,
    request: u64,
    accept: bool,
) -> Result<Option<PreparedProductionLicense>, CommandError> {
    let i = w
        .commerce
        .equipment_market
        .production_licensing
        .requests
        .binary_search_by_key(&request, |r| r.id)
        .map_err(|_| CommandError::not_found("production license request"))?;
    let r = w
        .commerce
        .equipment_market
        .production_licensing
        .requests
        .get(i)
        .cloned()
        .ok_or_else(|| CommandError::not_found("production license request"))?;
    if r.seller != seller || r.source.is_none() {
        return Err(CommandError::forbidden("only the requested licensor may answer this model request"));
    }
    if !accept {
        w.commerce.equipment_market.production_licensing.requests.remove(i);
        return Ok(None);
    }
    license_parties(w, CountryId(r.buyer), seller)?;
    if !r.scripted {
        can_request_production_license(w, CountryId(r.buyer), seller)?;
    }
    if !r.scripted && !has_license_access(w, CountryId(r.buyer), seller) {
        return Err(CommandError::forbidden("production license access revoked"));
    }
    let source = r.source.as_ref().ok_or(CommandError::invalid("missing license source"))?;
    let snapshot = freeze_license_source(w, host, seller, source)?;
    if snapshot.epoch().map_err(CommandError::invalid)? != r.source_epoch {
        return Err(CommandError::stale("requested source model changed; request the current version explicitly"));
    }
    let old = w
        .commerce
        .equipment_market
        .production_licensing
        .imports
        .iter()
        .find(|l| l.seller == seller && l.buyer == r.buyer && l.source == *source && l.source_epoch == r.source_epoch);
    Ok(Some(PreparedProductionLicense {
        existing_license: old.map(|l| l.id),
        existing_import: old.map(|l| l.local_id),
        request: r,
        snapshot,
    }))
}

/// Root first imports the physical model under its existing allocator.
/// The request is consumed only when that immutable import matches exactly.
pub fn commit_named_license_import(
    w: &mut World,
    host: &dyn EconomyHost,
    prepared: PreparedProductionLicense,
    local_id: u32,
) -> Result<u64, CommandError> {
    let r = &prepared.request;
    let i = w
        .commerce
        .equipment_market
        .production_licensing
        .requests
        .binary_search_by_key(&r.id, |r| r.id)
        .map_err(|_| CommandError::conflict("production license request no longer pending"))?;
    let current = w
        .commerce
        .equipment_market
        .production_licensing
        .requests
        .get(i)
        .ok_or_else(|| CommandError::conflict("production license request no longer pending"))?;
    if current.seller != r.seller
        || current.buyer != r.buyer
        || current.day != r.day
        || current.source != r.source
        || current.cost_factor != r.cost_factor
        || current.source_epoch != r.source_epoch
        || current.scripted != r.scripted
    {
        return Err(CommandError::stale("production license request changed during import"));
    }
    license_parties(w, CountryId(r.buyer), CountryId(r.seller))?;
    if !r.scripted {
        can_request_production_license(w, CountryId(r.buyer), CountryId(r.seller))?;
    }
    if prepared.snapshot.epoch().map_err(CommandError::invalid)? != r.source_epoch {
        return Err(CommandError::stale("prepared license snapshot changed during import"));
    }
    if (!r.scripted && !has_license_access(w, CountryId(r.buyer), CountryId(r.seller)))
        || freeze_license_source(w, host, CountryId(r.seller), r.source.as_ref().ok_or(CommandError::invalid("missing license source"))?)?
            .epoch()
            .map_err(CommandError::invalid)?
            != r.source_epoch
    {
        return Err(CommandError::stale("production license source/access changed during import"));
    }
    // Prepared values cross a public API boundary. A same-fit local model
    // from another license must not turn this reply into its renewal.
    let existing =
        w.commerce.equipment_market.production_licensing.imports.iter().find(|l| {
            l.seller == r.seller && l.buyer == r.buyer && Some(&l.source) == r.source.as_ref() && l.source_epoch == r.source_epoch
        });
    if existing.map(|l| l.id) != prepared.existing_license || existing.map(|l| l.local_id) != prepared.existing_import {
        return Err(CommandError::stale("prepared license renewal identity changed during import"));
    }
    if local_id == 0 || !license_local_matches(w, CountryId(r.buyer), local_id, &prepared.snapshot) {
        return Err(CommandError::invalid("imported license physical model differs from its source snapshot"));
    }
    let id = if let Some(id) = prepared.existing_license {
        let l = w
            .commerce
            .equipment_market
            .production_licensing
            .imports
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or(CommandError::not_found("license renewal"))?;
        if l.local_id != local_id || prepared.existing_import != Some(local_id) {
            return Err(CommandError::invalid("license renewal local identity mismatch"));
        }
        if !l.active {
            l.since = w.day;
        }
        l.cost_factor = r.cost_factor;
        l.active = true;
        id
    } else {
        if w.commerce
            .equipment_market
            .production_licensing
            .imports
            .iter()
            .any(|l| l.buyer == r.buyer && l.local_id == local_id && l.snapshot.is_naval() == prepared.snapshot.is_naval())
        {
            return Err(CommandError::conflict("imported model already has a license origin"));
        }
        let source = r.source.clone().ok_or(CommandError::invalid("missing license source"))?;
        w.commerce.equipment_market.production_licensing.imports.push(NamedProductionLicense {
            id: r.id,
            buyer: r.buyer,
            seller: r.seller,
            source,
            source_epoch: r.source_epoch,
            snapshot: prepared.snapshot,
            local_id,
            cost_factor: r.cost_factor,
            since: w.day,
            active: true,
        });
        w.commerce.equipment_market.production_licensing.imports.sort_by_key(|l| l.id);
        r.id
    };
    w.commerce.equipment_market.production_licensing.requests.remove(i);
    host.refresh_template_combat_of(w, r.buyer);
    Ok(id)
}

pub fn has_licensed_design_origin(w: &World, owner: CountryId, id: u32) -> bool {
    licensed_origin(w, owner, id, false).is_some()
}

pub fn has_licensed_naval_origin(w: &World, owner: CountryId, id: u32) -> bool {
    licensed_origin(w, owner, id, true).is_some()
}

pub fn licensed_mio_is_buyer_bound(w: &World, owner: CountryId, id: u32, naval: bool) -> bool {
    licensed_mio_is_buyer_bound_of(&w.commerce.equipment_market.production_licensing, owner, id, naval)
}

fn licensed_mio_is_buyer_bound_of(licensing: &ProductionLicensingState, owner: CountryId, id: u32, naval: bool) -> bool {
    licensed_origin_of(licensing, owner, id, naval).is_some()
        && licensing.derivatives.iter().any(|d| d.owner == owner && d.design == id && d.naval == naval && d.buyer_mio_bound)
}

pub fn licensed_naval_mio_snapshot(w: &World, owner: CountryId, id: u32) -> Option<&NavalEquipmentSnapshot> {
    licensed_origin(w, owner, id, true)?;
    w.naval.designs.get(owner.index())?.iter().find(|d| d.id == id).map(|d| &d.snapshot)
}

/// The first explicit buyer assignment pays its fee even if the catalog
/// organization number equals the foreign frozen team's number.
pub fn licensed_mio_change_xp(w: &World, owner: CountryId, parent: u32, naval: bool, mio: Option<u32>) -> i32 {
    let Some(m) = mio else { return 0 };
    let Some(instance) = w.production.mio.mios.get(m as usize) else { return 0 };
    let org = instance.org;
    let previous = if naval {
        w.naval.designs.get(owner.index()).and_then(|ds| ds.iter().find(|d| d.id == parent)).and_then(|d| d.snapshot.design_org)
    } else {
        w.equipment.equipment_designs.get(owner.index()).and_then(|ds| ds.iter().find(|d| d.id == parent)).and_then(|d| d.design_team)
    };
    if previous != Some(org) || licensed_origin(w, owner, parent, naval).is_some() && !licensed_mio_is_buyer_bound(w, owner, parent, naval)
    {
        crate::mio::mio_design_change_xp(w, m)
    } else {
        0
    }
}

pub fn record_licensed_derivative_with_mio(
    w: &mut World,
    owner: CountryId,
    design: u32,
    parent: u32,
    naval: bool,
    buyer_mio_bound: bool,
) -> Result<(), CommandError> {
    if licensed_origin(w, owner, parent, naval).is_none() {
        return Ok(());
    }
    let exists = if naval {
        w.naval.designs.get(owner.index()).is_some_and(|ds| ds.iter().any(|d| d.id == design && !d.retired))
    } else {
        crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), design).is_some()
    };
    if !exists || design <= parent || licensed_origin(w, owner, design, naval).is_some() {
        return Err(CommandError::invalid("invalid licensed derivative identity"));
    }
    let org = if naval {
        w.naval.designs.get(owner.index()).and_then(|ds| ds.iter().find(|d| d.id == design)).and_then(|d| d.snapshot.design_org)
    } else {
        crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), design).and_then(|d| d.design_team)
    };
    if buyer_mio_bound
        && org.is_none_or(|org| w.production.mio.mios.binary_search_by_key(&(owner, org), |m| (CountryId(m.country), m.org)).is_err())
    {
        return Err(CommandError::invalid("licensed derivative buyer MIO is not owned by country"));
    }
    w.commerce.equipment_market.production_licensing.derivatives.push(LicensedDerivative {
        owner: owner.raw(),
        design,
        parent,
        naval,
        buyer_mio_bound,
    });
    w.commerce.equipment_market.production_licensing.derivatives.sort_by_key(|d| (d.owner, d.naval, d.design));
    Ok(())
}

pub fn licensed_equipment_production_speed(w: &World, host: &dyn EconomyHost, owner: CountryId, id: u32) -> f64 {
    licensed_model_speed(w, host, owner, id, false)
}

pub fn licensed_naval_production_speed(w: &World, host: &dyn EconomyHost, owner: CountryId, id: u32) -> f64 {
    licensed_model_speed(w, host, owner, id, true)
}

pub fn licensed_upgrade_xp_factor(w: &World, owner: CountryId, parent: u32, naval: bool) -> f64 {
    if licensed_origin(w, owner, parent, naval).is_some() { w.st.defines.license_upgrade_xp_factor } else { 1.0 }
}

/// Overrides are replacements for the ordinary per-level linear cost;
/// the global license multiplier applies to module/other upgrade costs.
pub fn licensed_land_upgrade_xp(
    w: &World,
    owner: CountryId,
    parent: u32,
    plan: &aoww_data::equipment::DesignPlan,
    ordinary: i32,
) -> Result<i32, CommandError> {
    scale_licensed_xp(1, licensed_land_upgrade_xp_raw(w, owner, parent, plan, ordinary)?)
}

pub fn scale_licensed_xp(xp: i32, factor: f64) -> Result<i32, CommandError> {
    let scaled = xp as f64 * factor;
    if xp < 0 || !factor.is_finite() || factor < 0.0 || !scaled.is_finite() || scaled.round() > i32::MAX as f64 {
        return Err(CommandError::invalid("licensed design XP overflow"));
    }
    Ok(aoww_types::cast::f64_to_i32(scaled.round()))
}

pub fn named_license_civs_received(w: &World, host: &dyn EconomyHost, seller: CountryId) -> i64 {
    w.commerce
        .equipment_market
        .production_licensing
        .imports
        .iter()
        .filter(|l| l.seller == seller)
        .map(|l| named_license_cost(w, host, l))
        .sum()
}

pub fn named_license_civs_paid(w: &World, host: &dyn EconomyHost, buyer: CountryId) -> i64 {
    w.commerce
        .equipment_market
        .production_licensing
        .imports
        .iter()
        .filter(|l| l.buyer == buyer)
        .map(|l| named_license_cost(w, host, l))
        .sum()
}

fn license_parties(w: &World, buyer: CountryId, seller: CountryId) -> Result<(), CommandError> {
    license_parties_in(&crate::world_view::read(w), buyer, seller)
}

fn license_parties_in(read: &crate::world_view::EconomyRead<'_>, buyer: CountryId, seller: CountryId) -> Result<(), CommandError> {
    if buyer == seller || read.alive.get(buyer.index()) != Some(&true) || read.alive.get(seller.index()) != Some(&true) {
        return Err(CommandError::invalid("invalid production license countries"));
    }
    if read.wars.at_war(buyer.raw(), seller.raw()) {
        return Err(CommandError::forbidden("production licensing unavailable between enemies"));
    }
    Ok(())
}

fn insert_license_request(w: &mut World, request: LicenseRequest) -> Result<u64, CommandError> {
    let (mut econ, _) = crate::world_view::split(w);
    insert_license_request_in(&mut econ, request)
}

fn insert_license_request_in(econ: &mut crate::world_view::EconomyMut<'_>, mut request: LicenseRequest) -> Result<u64, CommandError> {
    if econ
        .commerce
        .equipment_market
        .production_licensing
        .requests
        .iter()
        .any(|r| r.buyer == request.buyer && r.seller == request.seller && r.source == request.source)
    {
        return Err(CommandError::conflict("production license request already pending"));
    }
    let id = econ.commerce.equipment_market.production_licensing.next_request;
    let next = id.checked_add(1).ok_or(CommandError::invalid("production license request ID overflow"))?;
    request.id = id;
    econ.commerce.equipment_market.production_licensing.requests.push(request);
    econ.commerce.equipment_market.production_licensing.next_request = next;
    Ok(id)
}

/// Script grants bypass the separate diplomatic access negotiation, just
/// as legacy create_production_license does. Players cannot set this flag.
pub fn request_script_named_production_license(
    w: &mut World,
    host: &dyn EconomyHost,
    buyer: CountryId,
    seller: CountryId,
    source: LicenseSource,
    cost_factor: f64,
) -> Result<u64, CommandError> {
    license_parties(w, buyer, seller)?;
    let cost_factor = checked_license_factor(cost_factor)?;
    let source_epoch = freeze_license_source(w, host, seller, &source)?.epoch().map_err(CommandError::invalid)?;
    insert_license_request(
        w,
        LicenseRequest {
            buyer: buyer.raw(),
            seller: seller.raw(),
            source: Some(source),
            source_epoch,
            cost_factor,
            day: w.day,
            scripted: true,
            ..Default::default()
        },
    )
}

fn license_local_matches(w: &World, owner: CountryId, id: u32, snapshot: &LicenseImportSnapshot) -> bool {
    license_local_matches_of(&w.equipment, &w.naval.designs, &w.air.air_service.aircraft_design_profiles, owner, id, snapshot)
}

fn license_local_matches_of(
    equipment: &aoww_world::EquipmentState,
    naval_designs: &[Vec<NavalDesign>],
    aircraft_design_profiles: &[aoww_economy::equipment_designs::AircraftDesignProfile],
    owner: CountryId,
    id: u32,
    snapshot: &LicenseImportSnapshot,
) -> bool {
    match snapshot {
        LicenseImportSnapshot::Equipment { design: source, aircraft } => {
            let Some(d) = equipment.equipment_designs.get(owner.index()).and_then(|ds| ds.iter().find(|d| d.id == id)) else {
                return false;
            };
            let profile_matches = match (aircraft, aoww_world::shared_reads::aircraft_design_profile(aircraft_design_profiles, id)) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    let mut a = a.clone();
                    a.design = id;
                    a.parent = 0;
                    a.xp_paid = 0;
                    a == *b
                }
                _ => false,
            };
            d.plan == source.plan
                && d.kind == source.kind
                && d.design_team == source.design_team
                && d.mio_equipment_bonus == source.mio_equipment_bonus
                && d.equipment_rewards.contains(&source.equipment_rewards)
                && profile_matches
        }
        LicenseImportSnapshot::Naval { design: source } => {
            naval_designs.get(owner.index()).and_then(|ds| ds.iter().find(|d| d.id == id)).is_some_and(|d| {
                d.hull == source.hull
                    && d.name_group == source.name_group
                    && d.modules == source.modules
                    && d.upgrades == source.upgrades
                    && d.snapshot.design_org == source.snapshot.design_org
                    && d.snapshot.equipment_bonus == source.snapshot.equipment_bonus
                    && d.snapshot.rewards.contains(&source.snapshot.rewards)
            })
        }
    }
}

fn licensed_origin(w: &World, owner: CountryId, id: u32, naval: bool) -> Option<&NamedProductionLicense> {
    licensed_origin_of(&w.commerce.equipment_market.production_licensing, owner, id, naval)
}

fn licensed_origin_of(licensing: &ProductionLicensingState, owner: CountryId, mut id: u32, naval: bool) -> Option<&NamedProductionLicense> {
    for _ in 0..=licensing.derivatives.len() {
        if let Some(l) = licensing.imports.iter().find(|l| l.buyer == owner && l.local_id == id && l.snapshot.is_naval() == naval) {
            return Some(l);
        }
        let d = licensing.derivatives.iter().find(|d| d.owner == owner && d.design == id && d.naval == naval)?;
        if d.parent >= id {
            return None;
        }
        id = d.parent;
    }
    None
}

/// A foreign organization is an immutable attribute snapshot, never an
/// implicit live assignment to a similarly numbered buyer MIO instance.
pub fn licensed_foreign_equipment_snapshot(w: &World, owner: CountryId, id: u32) -> Option<&EquipmentDesign> {
    licensed_foreign_equipment_snapshot_of(&w.commerce.equipment_market.production_licensing, &w.equipment, owner, id)
}

fn licensed_foreign_equipment_snapshot_of<'a>(
    licensing: &ProductionLicensingState,
    equipment: &'a aoww_world::EquipmentState,
    owner: CountryId,
    id: u32,
) -> Option<&'a EquipmentDesign> {
    if licensed_mio_is_buyer_bound_of(licensing, owner, id, false) {
        return None;
    }
    let origin = licensed_origin_of(licensing, owner, id, false)?;
    let LicenseImportSnapshot::Equipment { design: source, .. } = &origin.snapshot else { return None };
    let d = equipment.equipment_designs.get(owner.index())?.iter().find(|d| d.id == id)?;
    (source.design_team.is_some() && d.design_team == source.design_team && d.mio_equipment_bonus == source.mio_equipment_bonus)
        .then_some(d)
}

pub fn licensed_design_mio_valid(w: &World, owner: CountryId, d: &EquipmentDesign) -> bool {
    licensed_design_mio_valid_of(&w.commerce.equipment_market.production_licensing, &w.equipment, &w.production, owner, d)
}

fn licensed_design_mio_valid_of(
    licensing: &ProductionLicensingState,
    equipment: &aoww_world::EquipmentState,
    production: &aoww_world::ProductionState,
    owner: CountryId,
    d: &EquipmentDesign,
) -> bool {
    let Some(org) = d.design_team else {
        return !licensed_mio_is_buyer_bound_of(licensing, owner, d.id, false) && d.mio_equipment_bonus.is_empty();
    };
    if licensed_mio_is_buyer_bound_of(licensing, owner, d.id, false) {
        return production.mio.mios.binary_search_by_key(&(owner, org), |m| (CountryId(m.country), m.org)).is_ok();
    }
    licensed_foreign_equipment_snapshot_of(licensing, equipment, owner, d.id).is_some()
}

pub fn tick_production_licensing(w: &mut World) {
    let alive = &w.alive;
    let wars = &w.wars;
    let valid = |a: u16, b: u16| alive.get(a as usize) == Some(&true) && alive.get(b as usize) == Some(&true) && !wars.at_war(a, b);
    w.commerce.equipment_market.production_licensing.access.retain(|a| valid(a.buyer, a.seller));
    w.commerce.equipment_market.production_licensing.requests.retain(|r| valid(r.buyer, r.seller));
    for l in &mut w.commerce.equipment_market.production_licensing.imports {
        if !valid(l.buyer, l.seller) {
            l.active = false;
        }
    }
}

fn licensed_model_speed(w: &World, host: &dyn EconomyHost, owner: CountryId, id: u32, naval: bool) -> f64 {
    let Some(l) = licensed_origin(w, owner, id, naval) else { return 1.0 };
    // Owning the base technology does not confer authorship of a foreign variant.
    if !l.active {
        return (1.0 + w.st.defines.license_speed_no_license as f64).max(0.0);
    }
    let equipment = l.snapshot.equipment();
    let d = &w.st.defines;
    let c = owner.index();
    let year = w.st.license_catalog.year(equipment).unwrap_or(1936);
    let archetype = w.st.license_catalog.archetype(equipment);
    let own_year = w.research.researched.get(c).map_or(1936, |researched| {
        w.st.tech
            .techs
            .iter()
            .zip(researched)
            .filter(|&(_, &done)| done)
            .flat_map(|(t, _)| &t.enables)
            .filter(|e| w.st.license_catalog.archetype(e) == archetype)
            .filter_map(|e| w.st.license_catalog.year(e))
            .max()
            .unwrap_or(1936)
    });
    let years = year.saturating_sub(own_year.max(1936)).min(d.license_speed_max_years);
    let specific = license_equipment_mods(w, c, equipment);
    let m = w.countries.country_mods.get(c).copied().unwrap_or_default();
    let tech_factor = (1.0
        - m.license_tech_difference_speed as f64
        - specific.tech_difference as f64
        - host.relation_license_modifier(w, owner, CountryId(l.seller), "license_tech_difference_speed").unwrap_or(0.0))
    .max(0.0);
    (1.0 + d.license_base_speed as f64
        + d.license_speed_per_year as f64 * years as f64 * tech_factor
        + if aoww_world::same_faction(w, owner.raw(), l.seller) { 0.0 } else { d.license_speed_not_faction as f64 }
        + m.license_production_speed as f64
        + specific.speed as f64
        + host.relation_license_modifier(w, owner, CountryId(l.seller), "license_production_speed").unwrap_or(0.0))
    .max(0.0)
}

pub fn licensed_land_upgrade_xp_raw(
    w: &World,
    owner: CountryId,
    parent: u32,
    plan: &aoww_data::equipment::DesignPlan,
    ordinary: i32,
) -> Result<f64, CommandError> {
    if !has_licensed_design_origin(w, owner, parent) {
        return Ok(ordinary as f64);
    }
    let before = &crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), parent)
        .ok_or(CommandError::not_found("licensed parent"))?
        .plan;
    let mut normal_overrides = 0i32;
    let mut licensed_overrides = 0i32;
    for (name, &cost) in &w.st.license_catalog.licensed_upgrade_costs {
        let added = plan.upgrades.get(name).copied().unwrap_or(0).saturating_sub(before.upgrades.get(name).copied().unwrap_or(0));
        if added == 0 {
            continue;
        }
        let mut one = plan.clone();
        one.upgrades.retain(|key, _| key == name);
        normal_overrides = normal_overrides
            .checked_add(w.st.equipment.design_upgrade_xp(Some(before), &one).map_err(CommandError::invalid)?)
            .ok_or(CommandError::invalid("licensed upgrade XP overflow"))?;
        licensed_overrides = licensed_overrides
            .checked_add(
                cost.checked_mul(i32::try_from(added).map_err(|_| CommandError::invalid("licensed upgrade level overflow"))?)
                    .ok_or(CommandError::invalid("licensed upgrade XP overflow"))?,
            )
            .ok_or(CommandError::invalid("licensed upgrade XP overflow"))?;
    }
    let remainder =
        ordinary.checked_sub(normal_overrides).filter(|v| *v >= 0).ok_or(CommandError::invalid("invalid ordinary licensed upgrade XP"))?;
    let raw = remainder as f64 * licensed_upgrade_xp_factor(w, owner, parent, false) + licensed_overrides as f64;
    if !raw.is_finite() || raw < 0.0 || raw.round() > i32::MAX as f64 {
        return Err(CommandError::invalid("licensed upgrade XP overflow"));
    }
    Ok(raw)
}

pub fn state_production_licensing(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_production_licensing_in(&mut econ, &read, b)
}

/// [`state_production_licensing`] over the economy's state and the Core state it reads.
pub fn state_production_licensing_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.item(&mut econ.commerce.equipment_market.production_licensing);
    if !b.is_err()
        && !production_licensing_valid_of(
            &econ.commerce.equipment_market.production_licensing,
            econ.equipment,
            econ.production,
            read.naval_designs,
            read.aircraft_design_profiles,
            read.st,
            read.day,
        )
    {
        b.fail("invalid named production licensing state");
    }
}

pub fn production_licensing_valid(world: &World) -> bool {
    production_licensing_valid_of(
        &world.commerce.equipment_market.production_licensing,
        &world.equipment,
        &world.production,
        &world.naval.designs,
        &world.air.air_service.aircraft_design_profiles,
        &world.st,
        world.day,
    )
}

/// [`production_licensing_valid`] over the licensing state and the designs and organizations it names.
pub fn production_licensing_valid_of(
    licensing: &ProductionLicensingState,
    equipment: &aoww_world::EquipmentState,
    production: &aoww_world::ProductionState,
    naval_designs: &[Vec<NavalDesign>],
    aircraft_design_profiles: &[aoww_economy::equipment_designs::AircraftDesignProfile],
    st: &aoww_world::Static,
    day: u32,
) -> bool {
    let s = licensing;
    let n = st.n_countries;
    let parties = |a: u16, b: u16| a != b && (a as usize) < n && (b as usize) < n;
    if s.next_request == 0
        || s.access.pairs().any(|[a, b]| (a.seller, a.buyer) >= (b.seller, b.buyer))
        || s.access.iter().any(|a| !parties(a.seller, a.buyer))
        || s.requests.pairs().any(|[a, b]| a.id >= b.id)
        || s.imports.pairs().any(|[a, b]| a.id >= b.id)
        || s.derivatives.pairs().any(|[a, b]| (a.owner, a.naval, a.design) >= (b.owner, b.naval, b.design))
    {
        return false;
    }
    let mut ids = BTreeSet::new();
    let mut pending = BTreeSet::new();
    let mut local = BTreeSet::new();
    for r in &s.requests {
        if !parties(r.seller, r.buyer)
            || r.id == 0
            || r.id >= s.next_request
            || !ids.insert(r.id)
            || r.day > day
            || !pending.insert((r.seller, r.buyer, format!("{:?}", r.source)))
            || r.source.is_none() && (r.source_epoch != 0 || r.cost_factor != 0 || r.scripted)
            || r.source
                .as_ref()
                .is_some_and(|source| r.source_epoch == 0 || !license_source_identity_valid_of(st, equipment, CountryId(r.seller), source))
        {
            return false;
        }
    }
    for l in &s.imports {
        if !parties(l.seller, l.buyer)
            || l.id == 0
            || l.id >= s.next_request
            || !ids.insert(l.id)
            || l.since > day
            || l.local_id == 0
            || !local.insert((l.buyer, l.snapshot.is_naval(), l.local_id))
            || !license_source_identity_valid_of(st, equipment, CountryId(l.seller), &l.source)
            || !st.license_catalog.can_license(l.snapshot.equipment())
            || l.snapshot.epoch().ok() != Some(l.source_epoch)
            || !license_local_matches_of(equipment, naval_designs, aircraft_design_profiles, CountryId(l.buyer), l.local_id, &l.snapshot)
        {
            return false;
        }
        match (&l.source, &l.snapshot) {
            (LicenseSource::Equipment { design: id }, LicenseImportSnapshot::Equipment { design, .. }) if *id == design.id => {}
            (LicenseSource::BaseEquipment { equipment }, LicenseImportSnapshot::Equipment { design, aircraft: None })
                if design.id == 0 && equipment == &design.plan.equipment => {}
            (LicenseSource::Naval { hull, version }, LicenseImportSnapshot::Naval { design })
                if hull == &design.hull && design.name == version.as_deref().unwrap_or(hull) => {}
            _ => return false,
        }
    }
    for d in &s.derivatives {
        if d.owner as usize >= n
            || d.parent >= d.design
            || !local.insert((d.owner, d.naval, d.design))
            || licensed_origin_of(licensing, CountryId(d.owner), d.design, d.naval).is_none()
            || if d.naval {
                !naval_designs.get(d.owner as usize).is_some_and(|ds| ds.iter().any(|n| n.id == d.design))
            } else {
                let eq = equipment.equipment_designs.get(d.owner as usize);
                !eq.is_some_and(|ds| ds.iter().any(|n| n.id == d.design))
                    || eq.is_some_and(|ds| {
                        ds.iter()
                            .find(|n| n.id == d.design)
                            .is_some_and(|n| !licensed_design_mio_valid_of(licensing, equipment, production, CountryId(d.owner), n))
                    })
            }
        {
            return false;
        }
        let org = if d.naval {
            naval_designs.get(d.owner as usize).and_then(|ds| ds.iter().find(|n| n.id == d.design)).and_then(|n| n.snapshot.design_org)
        } else {
            equipment
                .equipment_designs
                .get(d.owner as usize)
                .and_then(|ds| ds.iter().find(|n| n.id == d.design))
                .and_then(|n| n.design_team)
        };
        if d.buyer_mio_bound
            && org.is_none_or(|org| production.mio.mios.binary_search_by_key(&(d.owner, org), |m| (m.country, m.org)).is_err())
        {
            return false;
        }
        if d.naval && !d.buyer_mio_bound {
            let Some(origin) = licensed_origin_of(licensing, CountryId(d.owner), d.design, true) else {
                return false;
            };
            let LicenseImportSnapshot::Naval { design: source } = &origin.snapshot else {
                return false;
            };
            let Some(current) =
                naval_designs.get(d.owner as usize).and_then(|ds| ds.iter().find(|n| n.id == d.design)).map(|n| &n.snapshot)
            else {
                return false;
            };
            if current != &source.snapshot {
                return false;
            }
        }
    }
    true
}

fn license_source_identity_valid_of(
    st: &aoww_world::Static,
    equipment: &aoww_world::EquipmentState,
    seller: CountryId,
    source: &LicenseSource,
) -> bool {
    match source {
        LicenseSource::BaseEquipment { equipment } => st.license_catalog.can_license(equipment),
        LicenseSource::Equipment { design } => {
            equipment.equipment_designs.get(seller.index()).is_some_and(|ds| ds.iter().any(|d| d.id == *design && *design != 0))
        }
        LicenseSource::Naval { hull, version } => {
            st.license_catalog.can_license(hull) && version.as_ref().is_none_or(|v| !v.trim().is_empty() && v == v.trim())
        }
    }
}
