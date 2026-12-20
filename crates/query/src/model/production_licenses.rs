//! Licensing UI data uses the existing licensing identities and validators.
use crate::view::production_licenses::*;
use aoww_sim_economy::licenses::{
    LicenseImportSnapshot, LicenseSource, NamedProductionLicense, ProductionLicense, license_cancellation_remaining,
    license_versions::has_license_access,
};
use aoww_types::CountryId;
use aoww_world::World;

pub struct Rules {
    pub request_error: fn(&World, CountryId, CountryId) -> Option<String>,
    pub freeze: fn(&World, CountryId, &LicenseSource) -> Option<LicenseImportSnapshot>,
    pub named_cost: fn(&World, &NamedProductionLicense) -> i64,
    pub cost: fn(&World, &ProductionLicense) -> i64,
}

pub fn assemble(w: &World, owner: u16, selected: Option<&str>, rules: &Rules) -> ProductionLicensesPanel {
    let mut p = ProductionLicensesPanel { country: owner, revision: w.session.player_command_journal.revision, ..Default::default() };
    if owner as usize >= w.st.n_countries {
        return p;
    }
    let selected_index = selected
        .and_then(|tag| w.st.tags.iter().position(|t| t == tag))
        .filter(|&c| c != owner as usize && w.alive.get(c).copied().unwrap_or(false));
    p.selected = selected_index.and_then(|c| w.st.tags.get(c).cloned());
    let mut selected_access = false;
    let mut selected_error = None;
    for (c, tag) in w.st.tags.iter().enumerate().filter(|(c, _)| *c != owner as usize && w.alive.get(*c).copied().unwrap_or(false)) {
        let seller = aoww_types::cast::to_u16(c);
        let access = has_license_access(w, CountryId(owner), CountryId(seller));
        let eligibility_error = (rules.request_error)(w, CountryId(owner), CountryId(seller));
        if selected_index == Some(c) {
            selected_access = access;
            selected_error = eligibility_error.clone();
        }
        let blocked = eligibility_error.or_else(|| access.then(|| "Production access already granted".into())).or_else(|| {
            w.commerce
                .equipment_market
                .production_licensing
                .requests
                .iter()
                .any(|r| r.buyer == owner && r.seller == seller && r.source.is_none())
                .then(|| "Access request pending".into())
        });
        p.sellers.push(LicenseSeller { tag: tag.clone(), access, access_blocked: blocked });
    }
    // Access is checked once per seller, before looking at any foreign model.
    if let Some(c) = selected_index.filter(|_| selected_access) {
        let mut sources: Vec<(String, LicenseSource)> =
            w.st.license_catalog
                .equipment_models()
                .into_iter()
                .map(|equipment| (equipment.clone(), LicenseSource::BaseEquipment { equipment }))
                .collect();
        if let Some(designs) = w.equipment.equipment_designs.get(c) {
            sources.extend(designs.iter().map(|d| (format!("{} · #{}", d.name, d.id), LicenseSource::Equipment { design: d.id })));
        }
        sources.extend(w.st.naval_catalog.hulls.keys().map(|h| (h.clone(), LicenseSource::Naval { hull: h.clone(), version: None })));
        let mut naval: std::collections::BTreeSet<(String, String)> =
            w.naval.designs.get(c).into_iter().flatten().map(|d| (d.hull.clone(), d.name.clone())).collect();
        naval.extend(
            w.naval
                .historical_designs
                .get(c)
                .into_iter()
                .flatten()
                .filter(|d| !d.pending && !d.name.is_empty())
                .map(|d| (d.hull.clone(), d.name.clone())),
        );
        sources
            .extend(naval.into_iter().map(|(hull, name)| (format!("{name} · {hull}"), LicenseSource::Naval { hull, version: Some(name) })));
        for (label, source) in sources {
            // Invalid/obsolete/foreign licensed models are absent, matching backend offerability.
            let Some(snapshot) = (rules.freeze)(w, CountryId(aoww_types::cast::to_u16(c)), &source) else {
                continue;
            };
            let daily_factories = (rules.named_cost)(
                w,
                &NamedProductionLicense {
                    buyer: owner,
                    seller: aoww_types::cast::to_u16(c),
                    source: source.clone(),
                    snapshot,
                    active: true,
                    cost_factor: 1000,
                    ..Default::default()
                },
            );
            let blocked = selected_error.clone().or_else(|| {
                w.commerce
                    .equipment_market
                    .production_licensing
                    .requests
                    .iter()
                    .any(|r| r.buyer == owner && r.seller == aoww_types::cast::to_u16(c) && r.source.as_ref() == Some(&source))
                    .then(|| "Model request pending".into())
            });
            p.models.push(LicenseModel { label, source, daily_factories, blocked });
        }
    }
    for a in w.commerce.equipment_market.production_licensing.access.iter().filter(|a| a.buyer == owner || a.seller == owner) {
        p.access.push(LicenseAccessRow {
            buyer: w.st.tags.get(a.buyer as usize).cloned().unwrap_or_default(),
            seller: w.st.tags.get(a.seller as usize).cloned().unwrap_or_default(),
            can_revoke: a.seller == owner,
        });
    }
    for r in w.commerce.equipment_market.production_licensing.requests.iter().filter(|r| r.buyer == owner || r.seller == owner) {
        let blocked = if r.scripted {
            (w.alive.get(r.buyer as usize) != Some(&true)
                || w.alive.get(r.seller as usize) != Some(&true)
                || w.wars.at_war(r.buyer, r.seller))
            .then(|| "Production licensing parties unavailable".into())
        } else {
            (rules.request_error)(w, CountryId(r.buyer), CountryId(r.seller))
        }
        .or_else(|| {
            r.source
                .is_some()
                .then(|| {
                    (!r.scripted && !has_license_access(w, CountryId(r.buyer), CountryId(r.seller)))
                        .then(|| "Production access revoked".into())
                })
                .flatten()
        });
        p.requests.push(LicenseRequestRow {
            id: r.id,
            buyer: w.st.tags.get(r.buyer as usize).cloned().unwrap_or_default(),
            seller: w.st.tags.get(r.seller as usize).cloned().unwrap_or_default(),
            source: r.source.clone(),
            factor: r.cost_factor as f64 / 1000.0,
            can_reply: r.seller == owner,
            accept_blocked: blocked,
        });
    }
    for l in w.commerce.equipment_market.production_licensing.imports.iter().filter(|l| l.buyer == owner || l.seller == owner) {
        p.contracts.push(LicenseContractRow {
            id: l.id,
            buyer: w.st.tags.get(l.buyer as usize).cloned().unwrap_or_default(),
            seller: w.st.tags.get(l.seller as usize).cloned().unwrap_or_default(),
            source: l.source.clone(),
            local_design: l.local_id,
            active: l.active,
            daily_factories: (rules.named_cost)(w, l),
            remaining_days: w.st.defines.license_min_active_days.saturating_sub(w.day.saturating_sub(l.since)),
        });
    }
    for l in w.commerce.equipment_market.licenses.iter().filter(|l| l.licensee == owner || l.licensor == owner) {
        let remaining = license_cancellation_remaining(w, CountryId(owner), l.licensor, l.licensee, &l.equipment);
        p.legacy_contracts.push(LegacyLicenseContractRow {
            buyer: w.st.tags.get(l.licensee as usize).cloned().unwrap_or_default(),
            seller: w.st.tags.get(l.licensor as usize).cloned().unwrap_or_default(),
            equipment: l.equipment.clone(),
            since: l.since,
            cost_factor: l.cost_factor as f64 / 1000.0,
            daily_factories: (rules.cost)(w, l),
            remaining_days: remaining.as_ref().copied().unwrap_or(0),
            blocked: remaining.err(),
        });
    }
    p
}
