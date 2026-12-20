//! Licence acceptance engine rule (docs/equipment.md#licence-acceptance-rule): each named term,
//! the threshold boundary and the sub-licensing rule.
use super::{GER, POL, license_acceptance_world};
use aoww_core::sim::CommandError;
use aoww_core::sim::CountryId;
use aoww_core::sim::DiplomacyCommand;
use aoww_core::sim::licenses::license_versions::ONWARD_LICENSING;
use aoww_core::sim::{Command, LicenseSource, World};
use aoww_core::testkit::diplomacy::set_subject_autonomy;
use aoww_core::testkit::licenses::LICENCE_ACCEPTANCE_OVERLORD_REQUEST;
use aoww_core::testkit::licenses::LicenceAcceptance;
use aoww_core::testkit::licenses::LicenceAcceptanceTerm;
use aoww_core::testkit::licenses::ai_accepts_licence;
use aoww_core::testkit::licenses::holds_model_only_by_licence;
use aoww_core::testkit::licenses::licence_acceptance;
use aoww_core::testkit::licenses::licence_acceptance_threshold;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::apply_command;
use aoww_core::testkit::steps::tick_license_replies;
use aoww_sim_politics::opinion_modifiers::change_opinion_modifier;
use aoww_sim_politics::relation_modifiers::change_relation_modifier;
use std::sync::Arc;

const NEW_GUN: &str = "artillery_equipment_2";

fn term(w: &World, seller: u16, buyer: u16, equipment: Option<&str>, which: LicenceAcceptanceTerm) -> Option<i64> {
    licence_acceptance(w, CountryId(seller), CountryId(buyer), equipment).term(which)
}

fn defines(w: &mut World) -> &mut aoww_core::defines::Defines {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines)
}

/// POL's relation modifier towards GER carries `ai_license_acceptance = value`.
fn relation_bonus(w: &mut World, value: &str) {
    let bonus =
        aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&format!("ai_license_acceptance = {value}")).0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).static_modifier_scripts.insert("license_bonus".into(), bonus);
    assert!(change_relation_modifier(w, CountryId(POL), GER, "license_bonus", false));
}

#[test]
fn opinion_term_is_the_exact_define_product_truncated_toward_zero() {
    let mut w = license_acceptance_world();
    assert!(change_opinion_modifier(&mut w, GER, POL, "good", false));
    // GER thinks +20 of POL, POL thinks -10 of GER.
    defines(&mut w).license_accept_opinion = 0.7;
    assert_eq!(
        term(&w, GER, POL, None, LicenceAcceptanceTerm::Opinion),
        Some(14),
        "0.7 is read as the script number 0.70000, so 20 × 0.7 is exactly 14 (an f32 product would truncate to 13)"
    );
    assert_eq!(term(&w, POL, GER, None, LicenceAcceptanceTerm::Opinion), Some(-7));
    defines(&mut w).license_accept_opinion = 0.45;
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::Opinion), Some(9));
    assert_eq!(term(&w, POL, GER, None, LicenceAcceptanceTerm::Opinion), Some(-4), "-4.5 truncates toward zero, not to -5");
    defines(&mut w).license_accept_opinion = f32::NAN;
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::Opinion), None, "an unknown weight is an unknown term");
    assert!(!ai_accepts_licence(&w, CountryId(GER), CountryId(POL), None));
}

#[test]
fn relation_modifier_term_is_the_directed_script_number_sum_truncated_toward_zero() {
    let mut w = license_acceptance_world();
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::RelationModifier), Some(0));
    relation_bonus(&mut w, "7.99999");
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::RelationModifier), Some(7));
    assert_eq!(
        term(&w, POL, GER, None, LicenceAcceptanceTerm::RelationModifier),
        Some(0),
        "the buyer owns the relation towards the seller"
    );
    relation_bonus(&mut w, "-7.99999");
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::RelationModifier), Some(-7));
}

#[test]
fn subject_term_uses_the_overlord_constant_or_the_puppet_define() {
    let mut w = license_acceptance_world();
    defines(&mut w).license_accept_puppet = 15;
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::Subject), Some(0));
    assert!(set_subject_autonomy(&mut w, CountryId(POL), CountryId(GER), "autonomy_dominion", 0.8));
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::Subject), Some(15), "the buyer is the seller's subject");
    assert_eq!(
        term(&w, POL, GER, None, LicenceAcceptanceTerm::Subject),
        Some(LICENCE_ACCEPTANCE_OVERLORD_REQUEST),
        "the seller is the buyer's subject"
    );
    assert_eq!(licence_acceptance(&w, CountryId(POL), CountryId(GER), None).total(), Some(LICENCE_ACCEPTANCE_OVERLORD_REQUEST));
}

#[test]
fn ideology_term_is_the_seller_acceptance_for_the_buyer_group_divided_by_five() {
    let mut w = license_acceptance_world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("reason".into(), script("enable = { always = yes } neutrality_acceptance = 44"));
    w.countries.country_dynamic_mods[GER as usize].insert("reason".into());
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::Ideology), Some(8), "44 / 5 truncates to 8");
    assert_eq!(licence_acceptance(&w, CountryId(GER), CountryId(POL), None).total(), Some(8));
    // An unknown term makes the whole score unknown: even an overlord request is not granted.
    assert!(set_subject_autonomy(&mut w, CountryId(GER), CountryId(POL), "autonomy_dominion", 0.8));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).ideology_groups).insert("custom_subtype".into(), "custom_group".into());
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::Ideology), None);
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::Subject), Some(LICENCE_ACCEPTANCE_OVERLORD_REQUEST));
    assert_eq!(licence_acceptance(&w, CountryId(GER), CountryId(POL), None).total(), None);
    assert!(!ai_accepts_licence(&w, CountryId(GER), CountryId(POL), None));
}

#[test]
fn same_faction_term_needs_a_shared_faction() {
    let mut w = license_acceptance_world();
    defines(&mut w).license_accept_same_faction = 20;
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::SameFaction), Some(0));
    w.diplomacy.factions.leader[GER as usize] = Some(GER);
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::SameFaction), Some(0), "the buyer is outside the faction");
    w.diplomacy.factions.leader[POL as usize] = Some(GER);
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::SameFaction), Some(20));
    assert_eq!(term(&w, POL, GER, Some(NEW_GUN), LicenceAcceptanceTerm::SameFaction), Some(20));
}

#[test]
fn technology_gap_term_applies_to_models_ahead_of_the_buyer_only() {
    let mut w = license_acceptance_world();
    // POL's newest own gun is 1936; the new gun is 1940.
    assert_eq!(term(&w, GER, POL, None, LicenceAcceptanceTerm::TechnologyGap), Some(0), "access requests carry no model");
    assert_eq!(term(&w, GER, POL, Some("artillery_equipment_1"), LicenceAcceptanceTerm::TechnologyGap), Some(0));
    assert_eq!(term(&w, GER, POL, Some(NEW_GUN), LicenceAcceptanceTerm::TechnologyGap), Some(-(10 + 2 * 4)));
    defines(&mut w).license_accept_tech_base = -5;
    assert_eq!(
        term(&w, GER, POL, Some(NEW_GUN), LicenceAcceptanceTerm::TechnologyGap),
        Some(-(-5 + 2 * 4)),
        "the term subtracts the defines as written"
    );
    w.research.researched[POL as usize] = vec![true, true];
    assert_eq!(term(&w, GER, POL, Some(NEW_GUN), LicenceAcceptanceTerm::TechnologyGap), Some(0), "the buyer has caught up");
}

#[test]
fn score_total_is_exact_and_an_overflow_is_unknown() {
    let mut w = license_acceptance_world();
    relation_bonus(&mut w, "3");
    defines(&mut w).license_accept_puppet = 15;
    assert!(set_subject_autonomy(&mut w, CountryId(POL), CountryId(GER), "autonomy_dominion", 0.8));
    let score = licence_acceptance(&w, CountryId(GER), CountryId(POL), Some(NEW_GUN));
    assert_eq!(score.total(), Some(3 + 15 - 18));
    let overflow =
        LicenceAcceptance { terms: score.terms.map(|(t, _)| (t, Some(if t == LicenceAcceptanceTerm::Opinion { i64::MAX } else { 1 }))) };
    assert_eq!(overflow.total(), None);
    assert!(!overflow.accepted(i64::MIN));
}

#[test]
fn threshold_boundary_below_at_and_above_drives_the_actual_reply() {
    let mut w = license_acceptance_world();
    defines(&mut w).diplomatic_good_bad_threshold = 5;
    assert_eq!(licence_acceptance_threshold(&w), 5);
    // Just below: 4.99999 truncates to 4 before the comparison.
    relation_bonus(&mut w, "4.99999");
    assert_eq!(licence_acceptance(&w, CountryId(GER), CountryId(POL), None).total(), Some(4));
    assert!(!ai_accepts_licence(&w, CountryId(GER), CountryId(POL), None));
    aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(POL), aoww_types::CountryId(GER))
        .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(POL), aoww_types::CountryId(GER)));
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty(), "a refused request is answered");
    // At the threshold.
    relation_bonus(&mut w, "5");
    assert!(ai_accepts_licence(&w, CountryId(GER), CountryId(POL), None));
    aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(POL), aoww_types::CountryId(GER))
        .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert!(aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(POL), aoww_types::CountryId(GER)));
    // Above it.
    relation_bonus(&mut w, "6");
    assert!(licence_acceptance(&w, CountryId(GER), CountryId(POL), None).accepted(5));
    assert!(ai_accepts_licence(&w, CountryId(GER), CountryId(POL), None));
    // The model request adds the technology gap: 6 - 18 is below the threshold, 23 - 18 is at it.
    let source = LicenseSource::BaseEquipment { equipment: NEW_GUN.into() };
    aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(POL),
        CountryId(GER),
        source.clone(),
        0.0,
    )
    .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert!(w.commerce.equipment_market.production_licensing.imports.is_empty());
    relation_bonus(&mut w, "23");
    assert_eq!(licence_acceptance(&w, CountryId(GER), CountryId(POL), Some(NEW_GUN)).total(), Some(5));
    aoww_core::sim::licenses::license_versions::request_named_production_license(&mut w, CountryId(POL), CountryId(GER), source, 0.0)
        .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert_eq!(w.commerce.equipment_market.production_licensing.imports.len(), 1);
}

#[test]
fn a_model_held_only_by_licence_cannot_be_licensed_onward() {
    let mut w = license_acceptance_world();
    // GER researched the new gun; POL holds it only by GER's licence.
    assert!(aoww_core::testkit::steps::create_license(&mut w, GER, POL, NEW_GUN, 0.0));
    assert!(holds_model_only_by_licence(&w, CountryId(POL), NEW_GUN));
    assert!(!holds_model_only_by_licence(&w, CountryId(GER), NEW_GUN));
    assert!(!holds_model_only_by_licence(&w, CountryId(POL), "artillery_equipment_1"), "a researched model is POL's own");
    // Script path.
    assert!(!aoww_core::testkit::steps::create_license(&mut w, POL, GER, NEW_GUN, 0.0));
    assert_eq!(w.commerce.equipment_market.licenses.len(), 1);
    // Diplomatic path: the player command is refused with the sub-licensing reason.
    let access =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(GER), aoww_types::CountryId(POL))
            .unwrap();
    aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(POL), access, true).unwrap();
    let source = LicenseSource::BaseEquipment { equipment: NEW_GUN.into() };
    assert_eq!(
        aoww_core::sim::licenses::license_versions::freeze_license_source(&w, CountryId(POL), &source).err(),
        Some(CommandError::Forbidden(ONWARD_LICENSING))
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(
        aoww_core::sim::licenses::license_versions::request_named_production_license(
            &mut w,
            CountryId(GER),
            CountryId(POL),
            source.clone(),
            0.0
        ),
        Err(CommandError::Forbidden(ONWARD_LICENSING))
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "the refused request changes nothing");
    assert!(w.commerce.equipment_market.production_licensing.requests.is_empty());
    let command = Command::Diplomacy(DiplomacyCommand::RequestProductionLicense {
        owner: CountryId(GER),
        seller: CountryId(POL),
        source: source.clone(),
        cost_factor: 0.0,
    });
    assert_eq!(apply_command(&mut w, &command), Err(CommandError::Forbidden(ONWARD_LICENSING)));
    // Once POL researches the model itself it may license it.
    w.research.researched[POL as usize] = vec![true, true];
    assert!(!holds_model_only_by_licence(&w, CountryId(POL), NEW_GUN));
    assert!(aoww_core::sim::licenses::license_versions::freeze_license_source(&w, CountryId(POL), &source).is_ok());
    assert_eq!(apply_command(&mut w, &command), Ok(()));
    assert!(aoww_core::testkit::steps::create_license(&mut w, POL, GER, NEW_GUN, 0.0));
}

#[test]
fn domestic_allow_without_tech_design_stays_licensable_when_base_model_is_also_licensed() {
    let mut w = license_acceptance_world();
    assert!(!aoww_core::sim::equipment_designs::design_type_unlocked(&w, CountryId(POL), NEW_GUN));
    let plan = w.st.equipment.resolve_design(NEW_GUN, None, &Default::default(), &Default::default()).unwrap();
    assert!(plan.complete);
    w.equipment.next_design_id = w.equipment.next_design_id.max(2);
    w.equipment.equipment_designs[POL as usize].push(aoww_core::sim::equipment_designs::EquipmentDesign {
        id: 1,
        version: 1,
        name: "Domestic Special".into(),
        plan,
        kind: w.st.equipment.kind_of(NEW_GUN),
        ready: true,
        allow_without_tech: true,
        ..Default::default()
    });
    assert!(aoww_core::testkit::steps::create_license(&mut w, GER, POL, NEW_GUN, 0.0));
    assert!(holds_model_only_by_licence(&w, CountryId(POL), NEW_GUN));
    let access =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(GER), aoww_types::CountryId(POL))
            .unwrap();
    aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(POL), access, true).unwrap();

    let base_source = LicenseSource::BaseEquipment { equipment: NEW_GUN.into() };
    assert_eq!(
        aoww_core::sim::licenses::license_versions::freeze_license_source(&w, CountryId(POL), &base_source).err(),
        Some(CommandError::Forbidden(ONWARD_LICENSING))
    );
    assert!(!aoww_core::testkit::steps::create_license(&mut w, POL, GER, NEW_GUN, 0.0));

    let authored_source = LicenseSource::Equipment { design: 1 };
    assert!(aoww_core::sim::licenses::license_versions::freeze_license_source(&w, CountryId(POL), &authored_source).is_ok());
    aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(GER),
        CountryId(POL),
        authored_source.clone(),
        0.0,
    )
    .unwrap();
    let path = aoww_core::testkit::TempSave::new("domestic-allow-without-tech-license");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.equipment.equipment_designs[POL as usize].clear();
    restored.commerce.equipment_market.production_licensing = Default::default();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&restored));
    assert!(aoww_core::sim::licenses::license_versions::freeze_license_source(&restored, CountryId(POL), &authored_source).is_ok());
    assert_eq!(restored.commerce.equipment_market.production_licensing.requests.len(), 1);
}
