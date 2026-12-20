use crate::characters::Character;
use crate::characters::Leader;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::sim::test_runtime::has_due_timed_unit_leader_trait;
use aoww_core::sim::test_runtime::next_timed_unit_leader_trait_expiry;
use aoww_core::sim::test_runtime::normalize_timed_unit_leader_traits;
use aoww_core::sim::test_runtime::remove_timed_unit_leader_trait;
use aoww_core::sim::test_runtime::timed_unit_leader_traits_valid;
use aoww_core::testkit::scenarios::add_timed_unit_leader_trait;
use aoww_core::testkit::scenarios::tick_timed_unit_leader_traits;
use std::sync::Arc;

/// Two countries, one recruited commander each.
fn leaders_world() -> World {
    let mut data = crate::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    for (index, owner) in [(0usize, 0usize), (1, 1)] {
        let id = format!("timed_trait_general_{index}");
        data.characters.by_id.insert(id.clone(), index as u32);
        data.characters.characters.push(Character {
            id: id.clone(),
            leader: Some(Leader { rank: "corps_commander".into(), ..Default::default() }),
            ..Default::default()
        });
        data.history[owner].recruited_characters.push(id);
    }
    crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0)
}

#[test]
fn a_timed_trait_is_visible_until_its_exact_hour_and_refreshes_instead_of_stacking() {
    let mut w = leaders_world();
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&w, 0, "wounded"));
    assert!(add_timed_unit_leader_trait(&mut w, 0, "wounded", 90, 0));
    assert_eq!(w.people.timed_unit_leader_traits.len(), 1);
    assert_eq!(w.people.timed_unit_leader_traits[0].due_hour, 90 * 24);
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&w, 0, "wounded"));
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&w, 1, "wounded"), "only the wounded leader carries it");
    // A second grant moves the deadline rather than adding a row.
    assert!(add_timed_unit_leader_trait(&mut w, 0, "wounded", 10, 24));
    assert_eq!(w.people.timed_unit_leader_traits.len(), 1);
    assert_eq!(w.people.timed_unit_leader_traits[0].due_hour, 24 + 10 * 24);
    assert!(has_due_timed_unit_leader_trait(&w, 264));
    assert_eq!(next_timed_unit_leader_trait_expiry(&w, 0), Some(264));
    tick_timed_unit_leader_traits(&mut w, 263);
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&w, 0, "wounded"));
    tick_timed_unit_leader_traits(&mut w, 264);
    assert!(w.people.timed_unit_leader_traits.is_empty(), "the exact due hour ends it");
    assert!(!aoww_core::testkit::scenarios::unit_leader_has_trait(&w, 0, "wounded"));
    assert!(timed_unit_leader_traits_valid(&w));
}

#[test]
fn a_removed_or_unknown_carrier_is_refused_and_a_retired_character_is_reconciled() {
    let mut w = leaders_world();
    assert!(!add_timed_unit_leader_trait(&mut w, 0, "", 1, 0), "an empty trait name is refused");
    assert!(!add_timed_unit_leader_trait(&mut w, 9, "wounded", 1, 0), "an unknown character is refused");
    assert!(add_timed_unit_leader_trait(&mut w, 0, "wounded", 1, 0));
    assert!(remove_timed_unit_leader_trait(&mut w, 0, "wounded"));
    assert!(!remove_timed_unit_leader_trait(&mut w, 0, "wounded"), "removing it twice reports nothing removed");
    assert!(add_timed_unit_leader_trait(&mut w, 0, "wounded", 1, 0));
    Arc::make_mut(&mut w.people.character_data).characters[0].leader = None;
    normalize_timed_unit_leader_traits(&mut w);
    assert!(w.people.timed_unit_leader_traits.is_empty(), "a character without a unit-leader role keeps none");
    assert!(timed_unit_leader_traits_valid(&w));
}
