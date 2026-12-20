use aoww_core::sim::CountryId;
use aoww_core::testkit::steps::clear_country_collaboration;
use aoww_core::testkit::steps::country_collaboration_raw;
use aoww_core::testkit::steps::state_country_collaboration;
#[cfg(test)]
use aoww_sim_politics::country_collaboration::country_collaboration_rows;
use std::sync::Arc;

use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::World;
use aoww_core::sim::{Agency, NONE, WarMode};
use aoww_sim_politics::country_collaboration::CountryCollaboration;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(12, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).installed_dlcs.insert("La Resistance".into());
    w
}

fn legacy(w: &mut World, builder: u16, rows: &[(u16, u16)]) {
    w.people.agency[builder as usize] = Some(Agency { collaboration: rows.to_vec(), ..Default::default() });
}

fn section(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_country_collaboration(w, &mut b);
    b.written().map_err(String::from)
}

fn load_section(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_country_collaboration(w, &mut b);
    b.done().map_err(String::from)
}

#[test]
fn country_collaboration_raw_zero_overrides_legacy_and_rows_merge_in_directed_order() {
    let mut w = fixture();
    legacy(&mut w, 0, &[(2, 450), (1, 300)]);
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(30_000));
    assert_eq!(country_collaboration_raw(&w, 1, 0), Ok(0));
    let prior = w.people.agency[0].as_ref().unwrap().collaboration.clone();
    assert_eq!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 0), Ok(true));
    assert_eq!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 0), Ok(false));
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(0));
    assert_eq!(country_collaboration_rows(&w, 0), Ok(vec![(1, 0), (2, 45_000)]));
    assert_eq!(w.people.agency[0].as_ref().unwrap().collaboration, prior, "read adapter and raw overlay preserve the old wire table");
    assert_eq!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 1, 0, 19), Ok(true));
    assert_eq!(country_collaboration_raw(&w, 1, 0), Ok(19));
    assert!(w.people.agency[1].is_none(), "native country status does not create an agency");
}

#[test]
fn country_collaboration_exact_feature_and_owned_state_gates_are_independent_of_agency() {
    let mut w = fixture();
    Arc::make_mut(&mut w.st).installed_dlcs.clear();
    Arc::make_mut(&mut w.st).installed_dlcs.insert("La Resistance Preorder Bonus".into());
    assert_eq!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 30_000), Ok(false));
    assert!(w.occupation.country_collaboration.is_empty());
    Arc::make_mut(&mut w.st).installed_dlcs.insert("La Resistance".into());
    let owners = w.state_owner.clone();
    for country in [0, 1] {
        w.state_owner = owners.iter().map(|&owner| if owner.raw() == country { aoww_types::CountryId(2) } else { owner }).collect();
        assert_eq!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, 30_000), Ok(false));
        assert!(w.occupation.country_collaboration.is_empty());
    }
    w.state_owner = owners;
    assert_eq!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, 30_000), Ok(true));
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(30_000));
    assert!(w.people.agency.iter().all(Option::is_none));
}

#[test]
fn country_collaboration_signed_updates_keep_raw_precision_clamp_and_refuse_overflow_atomically() {
    let mut w = fixture();
    assert_eq!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 19), Ok(true));
    assert_eq!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, 30_000), Ok(true));
    assert_eq!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, 45_000), Ok(true));
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(75_019));
    assert_eq!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, 45_000), Ok(true));
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(100_000));
    let before = w.occupation.country_collaboration.clone();
    assert!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, i64::MAX).is_err());
    assert!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, NONE, 1, 0).is_err());
    assert!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 3, 1).is_err());
    assert_eq!(w.occupation.country_collaboration, before);
    assert_eq!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, -100_001), Ok(true));
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(0));
    assert_eq!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, i64::MAX), Ok(true));
    assert_eq!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, i64::MIN), Ok(true));
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(0));
}

#[test]
fn country_collaboration_malformed_legacy_is_rejected_even_when_raw_shadows_it() {
    let mut w = fixture();
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 0).unwrap();
    for rows in [vec![(1, 300), (1, 450)], vec![(NONE, 1)], vec![(3, 1)], vec![(1, 1001)]] {
        legacy(&mut w, 0, &rows);
        let before = w.occupation.country_collaboration.clone();
        assert!(country_collaboration_raw(&w, 0, 1).is_err());
        assert!(country_collaboration_rows(&w, 0).is_err());
        assert!(aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 0).is_err());
        assert!(aoww_core::testkit::steps::add_country_collaboration_raw(&mut w, 0, 1, 1).is_err());
        assert!(section(&mut w).is_err());
        assert_eq!(w.occupation.country_collaboration, before);
    }
}

#[test]
fn country_collaboration_clear_removes_both_directions_without_reviving_legacy() {
    let mut w = fixture();
    legacy(&mut w, 0, &[(1, 300), (2, 450)]);
    legacy(&mut w, 1, &[(0, 500), (2, 200)]);
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 0).unwrap();
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 1, 0, 19).unwrap();
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 2, 1, 100).unwrap();
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 2, 123).unwrap();
    clear_country_collaboration(&mut w, CountryId(1));
    assert_eq!(country_collaboration_raw(&w, 0, 1), Ok(0));
    assert_eq!(country_collaboration_raw(&w, 1, 0), Ok(0));
    assert_eq!(country_collaboration_rows(&w, 1), Ok(vec![]));
    assert_eq!(country_collaboration_rows(&w, 2), Ok(vec![]));
    assert_eq!(country_collaboration_rows(&w, 0), Ok(vec![(2, 123)]));
    let before = section(&mut w).unwrap();
    clear_country_collaboration(&mut w, CountryId(1));
    assert_eq!(section(&mut w).unwrap(), before);
}

#[test]
fn country_collaboration_invalid_current_component_rows_are_not_installed() {
    let mut w = fixture();
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut w, 0, 1, 19).unwrap();
    let before = w.occupation.country_collaboration.clone();
    let row = |builder, target, raw| CountryCollaboration { builder, target, raw };
    for mut rows in [
        vec![row(1, 0, 1), row(0, 1, 1)],
        vec![row(0, 1, 1), row(0, 1, 2)],
        vec![row(NONE, 1, 0)],
        vec![row(0, 3, 0)],
        vec![row(0, 1, -1)],
        vec![row(0, 1, 100_001)],
    ] {
        let mut b = Bin::writer();
        b.header(&mut Header::default());
        b.vec(&mut rows); // Deliberately bypass World validation.
        assert!(load_section(&mut w, b.written().unwrap()).is_err());
        assert_eq!(w.occupation.country_collaboration, before);
    }
    let mut bytes = section(&mut w).unwrap();
    bytes.pop();
    assert!(load_section(&mut w, bytes).is_err());
    assert_eq!(w.occupation.country_collaboration, before);
}
