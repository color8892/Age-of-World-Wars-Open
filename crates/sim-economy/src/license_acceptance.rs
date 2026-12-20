//! Licence acceptance (engine rule, docs/equipment.md#licence-acceptance-rule): an AI licensor
//! answers a production-access or model request with a score made of named integer terms. The
//! request is accepted when every term is known and their sum is at or above the threshold.
//! Sub-licensing is refused before any score is taken: a country licenses only models it
//! researched or designs it authored, never what it holds by licence.
use super::World;
use crate::EconomyHost;
use aoww_data::modifiers::numeric::SCALE;
use aoww_types::CountryId;
use aoww_world::is_puppet_of;

/// Subject term when the seller is a subject of the buyer: an overlord's request is granted
/// whatever the other terms say. No define covers it, so it is a named engine constant.
pub const LICENCE_ACCEPTANCE_OVERLORD_REQUEST: i64 = 1000;

/// The seller's `<buyer group>_acceptance` modifiers are written on the scale of general
/// diplomatic acceptance; the licence score uses one fifth of their whole-unit sum. Named
/// engine constant (no define covers it).
pub const LICENCE_ACCEPTANCE_IDEOLOGY_DIVISOR: i32 = 5;

/// The named terms of the score, in the order they are added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicenceAcceptanceTerm {
    /// `LICENSE_ACCEPTANCE_OPINION_FACTOR` × the seller's opinion of the buyer.
    Opinion,
    /// The buyer → seller relation modifiers' `ai_license_acceptance`, weight 1.
    RelationModifier,
    /// [`LICENCE_ACCEPTANCE_OVERLORD_REQUEST`] or `LICENSE_ACCEPTANCE_PUPPET_BASE`.
    Subject,
    /// The seller's acceptance modifiers for the buyer's ruling group, ÷ [`LICENCE_ACCEPTANCE_IDEOLOGY_DIVISOR`].
    Ideology,
    /// `LICENSE_ACCEPTANCE_SAME_FACTION` when the two share a faction.
    SameFaction,
    /// Model requests only: −(`LICENSE_ACCEPTANCE_TECH_DIFFERENCE_BASE` +
    /// `LICENSE_ACCEPTANCE_TECH_DIFFERENCE` × years ahead) when the model is ahead of the buyer.
    TechnologyGap,
}

/// One evaluated score. A term is `None` when its input is unknown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenceAcceptance {
    pub terms: [(LicenceAcceptanceTerm, Option<i64>); 6],
}

impl LicenceAcceptance {
    #[cfg(any(test, feature = "test-support"))]
    pub fn term(&self, term: LicenceAcceptanceTerm) -> Option<i64> {
        self.terms.iter().find(|(t, _)| *t == term).and_then(|(_, v)| *v)
    }

    /// The exact integer sum, unknown when any term is unknown or the sum overflows.
    pub fn total(&self) -> Option<i64> {
        self.terms.iter().try_fold(0i64, |sum, (_, v)| sum.checked_add((*v)?))
    }

    /// Accepted when the total is known and at or above `threshold`.
    pub fn accepted(&self, threshold: i64) -> bool {
        self.total().is_some_and(|total| total >= threshold)
    }
}

/// `NAI.DIPLOMATIC_ACTION_GOOD_BAD_RATIO_THRESHOLD`, which the loader truncates toward zero.
pub fn licence_acceptance_threshold(w: &World) -> i64 {
    i64::from(w.st.defines.diplomatic_good_bad_threshold)
}

/// The score `seller` gives `buyer`'s request: `equipment` is the requested model, `None` for
/// a production-access request.
pub fn licence_acceptance(
    w: &World,
    host: &dyn EconomyHost,
    seller: CountryId,
    buyer: CountryId,
    equipment: Option<&str>,
) -> LicenceAcceptance {
    let d = &w.st.defines;
    let same_faction = if aoww_world::same_faction(w, seller.raw(), buyer.raw()) { i64::from(d.license_accept_same_faction) } else { 0 };
    LicenceAcceptance {
        terms: [
            (LicenceAcceptanceTerm::Opinion, opinion_term(w, host, seller, buyer)),
            (LicenceAcceptanceTerm::RelationModifier, relation_modifier_term(w, host, seller, buyer)),
            (LicenceAcceptanceTerm::Subject, Some(license_subject_acceptance_points(w, seller, buyer))),
            (
                LicenceAcceptanceTerm::Ideology,
                crate::license_ideology::license_ideological_acceptance_points(w, host, seller, buyer).map(i64::from),
            ),
            (LicenceAcceptanceTerm::SameFaction, Some(same_faction)),
            (LicenceAcceptanceTerm::TechnologyGap, Some(equipment.map_or(0, |e| technology_gap_term(w, buyer, e)))),
        ],
    }
}

/// Whether an AI `seller` grants the request.
pub fn ai_accepts_licence(w: &World, host: &dyn EconomyHost, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> bool {
    licence_acceptance(w, host, seller, buyer, equipment).accepted(licence_acceptance_threshold(w))
}

/// The score as a number for tests; `NaN` when it is unknown.
#[cfg(any(test, feature = "test-support"))]
pub fn ai_license_acceptance(w: &World, host: &dyn EconomyHost, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> f64 {
    licence_acceptance(w, host, seller, buyer, equipment).total().map_or(f64::NAN, |v| v as f64)
}

/// Opinion in thousandths × the factor as a script number, truncated toward zero to a unit.
fn opinion_term(w: &World, host: &dyn EconomyHost, seller: CountryId, buyer: CountryId) -> Option<i64> {
    let opinion = host
        .diplomatic_opinion_milli(w, seller.raw(), buyer.raw())
        .or_else(|| host.checked_script_opinion_milli(w, seller.raw(), buyer.raw(), false))?;
    let factor = w.st.defines.license_opinion_factor_raw()?;
    i64::try_from(i128::from(opinion) * i128::from(factor) / (1000 * i128::from(SCALE))).ok()
}

/// The exact script-number sum of the relation modifiers, truncated toward zero to a unit.
fn relation_modifier_term(w: &World, host: &dyn EconomyHost, seller: CountryId, buyer: CountryId) -> Option<i64> {
    Some(host.relation_license_modifier_raw(w, buyer, seller, "ai_license_acceptance")? / SCALE)
}

/// Seller-is-subject first: the first matching direction wins and the two never add. Direct
/// overlord identity only, at any autonomy level.
pub fn license_subject_acceptance_points(w: &World, seller: CountryId, buyer: CountryId) -> i64 {
    if is_puppet_of(w, seller.raw(), buyer.raw()) {
        LICENCE_ACCEPTANCE_OVERLORD_REQUEST
    } else if is_puppet_of(w, buyer.raw(), seller.raw()) {
        i64::from(w.st.defines.license_accept_puppet)
    } else {
        0
    }
}

/// Zero when the model is not ahead of the buyer; otherwise −(base + per-year × years ahead).
fn technology_gap_term(w: &World, buyer: CountryId, equipment: &str) -> i64 {
    let years = i64::from(license_years_ahead(w, buyer, equipment));
    if years == 0 {
        return 0;
    }
    let d = &w.st.defines;
    -(i64::from(d.license_accept_tech_base) + i64::from(d.license_accept_tech_year) * years)
}

/// Years the model `equipment` is ahead of the newest equipment of its archetype `buyer` has
/// researched (1936 when none), as production licences count them.
pub fn license_years_ahead(w: &World, buyer: CountryId, equipment: &str) -> u32 {
    let catalog = &w.st.license_catalog;
    let year = catalog.year(equipment).unwrap_or(1936);
    let archetype = catalog.archetype(equipment);
    let own =
        w.st.tech
            .techs
            .iter()
            .zip(w.research.researched.get(buyer.index()).into_iter().flatten())
            .filter(|&(_, &done)| done)
            .flat_map(|(t, _)| &t.enables)
            .filter(|e| catalog.archetype(e) == archetype)
            .filter_map(|e| catalog.year(e))
            .max()
            .unwrap_or(1936);
    year.saturating_sub(own.max(1936))
}

/// Sub-licensing rule: `holder` has not researched `equipment` itself and holds it through an
/// incoming licence (an original-model licence or a named import of that model). Such a model
/// cannot be licensed onward on any path.
pub fn holds_model_only_by_licence(w: &World, holder: CountryId, equipment: &str) -> bool {
    let market = &w.commerce.equipment_market;
    !crate::equipment_designs::design_type_unlocked(w, holder, equipment)
        && (market.licenses.iter().any(|l| l.licensee == holder.raw() && l.equipment == equipment)
            || market.production_licensing.imports.iter().any(|l| l.buyer == holder.raw() && l.snapshot.equipment() == equipment))
}

// Tests: sim/license_acceptance_tests.rs, a child of the relations tests that share its world.
