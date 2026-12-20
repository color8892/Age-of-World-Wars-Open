use super::{GER, POL, license_acceptance_world, world};
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::world_autonomy::is_puppet_of;
use aoww_core::testkit::diplomacy::set_subject_autonomy;
use aoww_core::testkit::licenses::license_subject_acceptance_points;
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::tick_license_replies;
use std::sync::Arc;

#[test]
fn license_subject_reason_uses_direction_precedence_and_broad_subject_status() {
    let mut w = world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).license_accept_puppet = -37;
    Arc::make_mut(&mut w.st).autonomy_states.iter_mut().find(|state| state.id == "autonomy_dominion").unwrap().is_puppet = false;
    assert_eq!(license_subject_acceptance_points(&w, CountryId(GER), CountryId(POL)), 0);
    assert!(set_subject_autonomy(&mut w, CountryId(POL), CountryId(GER), "autonomy_dominion", 0.8));
    assert_eq!(license_subject_acceptance_points(&w, CountryId(GER), CountryId(POL)), -37);
    assert_eq!(license_subject_acceptance_points(&w, CountryId(POL), CountryId(GER)), 1000);
    assert!(set_subject_autonomy(&mut w, CountryId(POL), CountryId(GER), "autonomy_free", 1.0));
    assert!(set_subject_autonomy(&mut w, CountryId(GER), CountryId(POL), "autonomy_dominion", 0.8));
    assert_eq!(
        license_subject_acceptance_points(&w, CountryId(GER), CountryId(POL)),
        1000,
        "seller-subject bonus is independent of the configurable reverse bonus"
    );
    // Invalid cyclic topology is only a read witness, never serialized. The engine rule:
    // the first matching direction wins instead of adding the two subject bonuses.
    w.diplomacy.subjects.overlord[POL as usize] = Some(GER);
    assert_eq!(license_subject_acceptance_points(&w, CountryId(GER), CountryId(POL)), 1000);
}

#[test]
fn license_subject_reason_does_not_borrow_third_country_or_indirect_ancestry() {
    let data = aoww_core::testkit::grid_data(18, 6, &["GER", "POL", "FRA"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    let fra = data.tag("FRA").unwrap();
    assert!(set_subject_autonomy(&mut w, CountryId(GER), CountryId(fra), "autonomy_dominion", 0.8));
    assert!(set_subject_autonomy(&mut w, CountryId(POL), CountryId(fra), "autonomy_dominion", 0.8));
    assert_eq!(license_subject_acceptance_points(&w, CountryId(GER), CountryId(POL)), 0);
    assert!(set_subject_autonomy(&mut w, CountryId(POL), CountryId(fra), "autonomy_free", 1.0));
    assert!(set_subject_autonomy(&mut w, CountryId(fra), CountryId(POL), "autonomy_dominion", 0.8));
    aoww_core::assert_world_unchanged!(w, {
        assert_eq!(
            license_subject_acceptance_points(&w, CountryId(GER), CountryId(POL)),
            0,
            "an indirect overlord does not satisfy subject-of"
        );
    });
}

#[test]
fn license_seller_subject_bonus_drives_real_pending_reply_and_survives_full_save() {
    let mut w = license_acceptance_world();
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None), 0.0);
    let rejected =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(POL), aoww_types::CountryId(GER))
            .unwrap();
    w.day += 1;
    tick_license_replies(&mut w);
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(POL), aoww_types::CountryId(GER)));
    assert!(w.commerce.equipment_market.production_licensing.requests.iter().all(|request| request.id != rejected));
    assert!(set_subject_autonomy(&mut w, CountryId(GER), CountryId(POL), "autonomy_dominion", 0.8));
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None), 1000.0);
    aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(POL), aoww_types::CountryId(GER))
        .unwrap();
    let path = aoww_core::testkit::TempSave::new("license-subject");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.commerce.equipment_market.production_licensing.requests.clear();
    assert!(set_subject_autonomy(&mut loaded, CountryId(GER), CountryId(POL), "autonomy_free", 1.0));
    assert!(!is_puppet_of(&loaded, GER, POL));
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert!(is_puppet_of(&loaded, GER, POL), "the subject relation is restored along with the pending request");
    for current in [&mut w, &mut loaded] {
        current.day += 1;
        tick_license_replies(current);
        assert!(aoww_core::sim::licenses::license_versions::has_license_access(
            current,
            aoww_types::CountryId(POL),
            aoww_types::CountryId(GER)
        ));
        assert!(!aoww_core::sim::licenses::license_versions::has_license_access(
            current,
            aoww_types::CountryId(GER),
            aoww_types::CountryId(POL)
        ));
        assert!(current.commerce.equipment_market.production_licensing.requests.is_empty());
        let before = aoww_core::testkit::world_bytes(current);
        tick_license_replies(current);
        assert_eq!(aoww_core::testkit::world_bytes(current), before, "answered request is not emitted again");
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
}
