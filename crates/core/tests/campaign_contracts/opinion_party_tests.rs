use aoww_core::country_ai::Ideology;
use aoww_core::game_data::LeaderInfo;
use aoww_core::game_data::RosterLeader;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::diplomatic_opinion_milli;
use aoww_core::testkit::steps::tick_license_replies;
use aoww_sim_politics::opinion_modifiers::ruling_party_opinion_modifier;
use std::sync::Arc;

fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::make_mut(&mut w.st);
    for (id, group) in [("despotism", "neutrality"), ("oligarchism", "neutrality"), ("liberalism", "democratic")] {
        Arc::make_mut(&mut st.ideology_groups).insert(id.into(), group.into());
    }
    st.opinion_data = Arc::new(
        [("same_ruling_party".into(), Some(20)), ("similar_ruling_party".into(), Some(10)), ("different_party_types".into(), Some(-10))]
            .into_iter()
            .collect(),
    );
    w.politics.ideology.fill(Ideology::Neutrality);
    w.session.human_country = None;
    w.people.leader_roster.iter_mut().for_each(Vec::clear);
    w
}
fn role(group: &str, ideology: &str) -> RosterLeader {
    RosterLeader { group: group.into(), ideology: ideology.into(), leader: LeaderInfo::default() }
}

#[test]
fn ruling_party_source_selection_handles_missing_and_first_leaders() {
    let mut w = fixture();
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("similar_ruling_party"));
    w.people.leader_roster[0].push(role("neutrality", "despotism"));
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("similar_ruling_party"));
    w.people.leader_roster[1] = vec![role("neutrality", "oligarchism"), role("neutrality", "despotism")];
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("similar_ruling_party"), "compare first leader, not any matching successor");
    w.people.leader_roster[1].swap(0, 1);
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("same_ruling_party"));
    w.politics.ideology[1] = Ideology::Democratic;
    w.people.leader_roster[1] = vec![role("democratic", "liberalism")];
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("different_party_types"));
    // A synthetic inconsistent roster isolates native comparison order:
    // equal leader-ideology pointers win before the group fallback.
    w.people.leader_roster[1] = vec![role("democratic", "despotism")];
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("same_ruling_party"));
    w.people.leader_roster[0].clear();
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("different_party_types"));
}

#[test]
fn ruling_party_unrepresented_identity_does_not_become_equal_tokens() {
    let mut w = fixture();
    for token in ["", "unregistered"] {
        w.people.leader_roster[0] = vec![role("neutrality", token)];
        w.people.leader_roster[1] = vec![role("neutrality", token)];
        assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), None);
    }
    w.people.leader_roster[1].clear();
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), Some("similar_ruling_party"), "absent leader skips ideology comparison");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).ideology_groups).insert("custom".into(), "custom_group".into());
    assert_eq!(ruling_party_opinion_modifier(&w, 0, 1), None, "four-party World cannot recover a custom ruling group");
    assert_eq!(ruling_party_opinion_modifier(&w, 0, u16::MAX), None);
}

#[test]
fn ruling_party_missing_leader_reaches_opinion_and_actual_license_reply() {
    let mut w = fixture();
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(10000));
    assert_eq!(
        ai_license_acceptance(&w, CountryId(0), CountryId(1), None),
        4.0,
        "the 0.4 define is read as the script number 0.40000, not a widened f32"
    );
    let request =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(1), aoww_types::CountryId(0))
            .unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    let path = aoww_core::testkit::TempSave::new("party-opinion");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = fixture();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&restored), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    for current in [&mut w, &mut restored] {
        current.day += 1;
        tick_license_replies(current);
        assert!(current.commerce.equipment_market.production_licensing.requests.iter().all(|r| r.id != request));
        assert!(aoww_core::sim::licenses::license_versions::has_license_access(
            current,
            aoww_types::CountryId(1),
            aoww_types::CountryId(0)
        ));
        let once = aoww_core::testkit::world_bytes(current);
        tick_license_replies(current);
        assert_eq!(aoww_core::testkit::world_bytes(current), once);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
}
