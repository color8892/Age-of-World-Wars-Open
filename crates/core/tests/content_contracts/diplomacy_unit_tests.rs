use aoww_core::diplomacy::{RequestKind, WargoalBook, WargoalEntry, wargoal_expire_day};
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::respond_diplomatic_request;
use aoww_core::testkit::steps::send_diplomatic_request;
use aoww_core::testkit::steps::tick_diplomacy_requests;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn requests_accept_reject_expire_and_survive_saves() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (ger, ita, pol) = (data.tag("GER").unwrap(), data.tag("ITA").unwrap(), data.tag("POL").unwrap());
    w.session.human_country = Some(ita);
    send_diplomatic_request(&mut w, ger, ita, RequestKind::FactionInvite);
    assert_eq!(w.diplomacy.pending_diplomacy.len(), 1);
    respond_diplomatic_request(&mut w, ita, ger, RequestKind::FactionInvite, false);
    assert!(!aoww_core::sim::world_autonomy::same_faction(&w, ger, ita));
    send_diplomatic_request(&mut w, ger, ita, RequestKind::FactionInvite);
    respond_diplomatic_request(&mut w, ita, ger, RequestKind::FactionInvite, true);
    assert!(aoww_core::sim::world_autonomy::same_faction(&w, ger, ita));

    w.session.human_country = Some(pol);
    send_diplomatic_request(&mut w, ger, pol, RequestKind::NonAggression);
    respond_diplomatic_request(&mut w, pol, ger, RequestKind::NonAggression, true);
    assert!(aoww_core::diplomacy::non_aggression_until(&w, ger, pol).is_some());
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    assert!(!w.wars.at_war(ger, pol));

    send_diplomatic_request(&mut w, ger, pol, RequestKind::MilitaryAccess);
    assert_eq!(w.diplomacy.pending_diplomacy.len(), 1);
    let save_dir = std::path::Path::new("target/test_saves");
    std::fs::create_dir_all(save_dir).unwrap();
    let path = save_dir.join(format!("aoww-diplomacy-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = aoww_core::testkit::real_world(WarMode::None).unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.diplomacy.pending_diplomacy, w.diplomacy.pending_diplomacy);
    assert_eq!(loaded.diplomacy.non_aggression, w.diplomacy.non_aggression);
    loaded.day += 15;
    tick_diplomacy_requests(&mut loaded);
    assert!(loaded.diplomacy.pending_diplomacy.is_empty());
    assert!(loaded.diplomacy.diplomacy_outcomes.iter().any(|o| o.kind == RequestKind::MilitaryAccess && !o.accepted));
}

/// The vanilla `common/wargoals` expire column, as the loader reads it.
fn native_table() -> Vec<aoww_core::game_data::WargoalType> {
    let expire = |id: &str, days: Option<u32>| aoww_core::game_data::WargoalType { id: id.to_owned(), expire_days: days };
    vec![
        expire("take_state", Some(60)),
        expire("take_state_focus", Some(730)),
        expire("puppet_wargoal_focus", Some(730)),
        expire("take_claimed_state", None),
        expire("take_core_state", None),
        expire("annex_everything", None),
        expire("civil_war", None),
        expire("topple_government", None),
        expire("liberate_wargoal", Some(730)),
        expire("independence_wargoal", None),
    ]
}

#[test]
fn wargoal_book_resolves_native_expire_days_and_keeps_unknown_types_permanent() {
    let table = native_table();
    let mut book = WargoalBook::new(3);
    // A justified goal maps to `take_state`: usable for exactly 60 days
    // counting the acquisition day, lapsing on day 100 + 60.
    assert_eq!(wargoal_expire_day(&table, "take_state", 100), Ok(Some(160)));
    assert_eq!(wargoal_expire_day(&table, "take_state_focus", 100), Ok(Some(830)));
    // Claims, cores and the other four types never expire; an unknown
    // type must not invent a deadline either.
    assert_eq!(wargoal_expire_day(&table, "take_core_state", 100), Ok(None));
    assert_eq!(wargoal_expire_day(&table, "annex_everything", 100), Ok(None));
    assert_eq!(wargoal_expire_day(&table, "not_a_type", 100), Ok(None));

    assert!(book.register(0, 7, "take_state", wargoal_expire_day(&table, "take_state", 100).unwrap()));
    assert!(book.register(0, 7, "annex_everything", None));
    assert!(book.manages(0, 7));
    assert!(!book.manages(1, 7), "no entry for a country that registered nothing");
    assert_eq!(
        book.rows[0],
        vec![
            WargoalEntry { target: 7, kind: "annex_everything".into(), expire_day: None, generator: None },
            WargoalEntry { target: 7, kind: "take_state".into(), expire_day: Some(160), generator: None },
        ],
        "entries stay sorted by (target, kind)"
    );
    assert!(!book.register(9, 7, "take_state", None), "out-of-range country is refused");
}

#[test]
fn wargoal_book_expires_due_entries_once_and_keeps_permanent_ones() {
    let mut book = WargoalBook::new(2);
    book.register(0, 7, "take_state", Some(160));
    book.register(0, 7, "annex_everything", None);
    book.register(1, 8, "take_state_focus", Some(830));
    // The goal stays usable on its last of 60 days (159)...
    assert!(book.expire_due(159).is_empty());
    // ...and lapses exactly once on the boundary day, never again.
    assert_eq!(book.expire_due(160), vec![(0, 7, "take_state".to_owned())]);
    assert_eq!(book.expire_due(161), Vec::<(usize, u16, String)>::new(), "a fired expiry cannot re-fire");
    assert!(book.manages(0, 7), "the permanent type keeps the target managed");
    assert!(book.manages(1, 8), "a 730-day goal outlives the 60-day one");
    assert_eq!(book.expire_due(830), vec![(1, 8, "take_state_focus".to_owned())]);
    assert!(!book.manages(1, 8));
}

#[test]
fn wargoal_book_multi_type_expiry_removes_the_target_only_on_the_last_kind() {
    let mut book = WargoalBook::new(1);
    book.register(0, 7, "take_state", Some(160));
    book.register(0, 7, "take_state_focus", Some(830));
    assert_eq!(book.expire_due(160), vec![(0, 7, "take_state".to_owned())]);
    assert!(book.manages(0, 7), "the target stays managed while the focus goal runs");
    assert_eq!(book.expire_due(830), vec![(0, 7, "take_state_focus".to_owned())]);
    assert!(!book.manages(0, 7), "the caller can drop the target once the last kind is gone");
}

#[test]
fn wargoal_book_re_registered_goal_starts_a_fresh_term() {
    let mut book = WargoalBook::new(1);
    assert!(book.register(0, 7, "take_state", Some(160)));
    assert!(book.register(0, 7, "take_state", Some(999)), "a repeated pair is a no-op success");
    assert_eq!(book.rows[0][0].expire_day, Some(160), "the repeated pair keeps its first term");
    assert_eq!(book.expire_due(160), vec![(0, 7, "take_state".to_owned())]);
    assert!(book.expire_due(160).is_empty() && book.expire_due(219).is_empty());
    assert!(book.register(0, 7, "take_state", Some(220)));
    assert_eq!(book.expire_due(220), vec![(0, 7, "take_state".to_owned())], "the new term fires once, on its own boundary");
}

#[test]
fn wargoal_generator_registration_keeps_first_value_and_refreshes_after_expiry() {
    let mut book = WargoalBook::new(1);
    assert!(book.register_with_generator(0, 7, "take_state_focus", Some(10), Some(&[2, 8])));
    assert!(book.register_with_generator(0, 7, "take_state_focus", Some(20), Some(&[4, 9])));
    assert_eq!(book.rows[0][0].expire_day, Some(10), "duplicate rights keep the first expiry");
    assert_eq!(book.rows[0][0].generator, Some(vec![2, 8]), "duplicate rights keep the first generator");

    assert!(book.register_with_generator(0, 7, "take_state", None, Some(&[])));
    assert_eq!(book.rows[0][0].generator, Some(Vec::new()), "an explicit empty generator differs from omission");
    assert_eq!(book.rows[0][1].generator, Some(vec![2, 8]));
    assert!(!book.register_with_generator(0, 7, "annex_everything", None, Some(&[0])));
    assert!(!book.register_with_generator(0, 7, "annex_everything", None, Some(&[3, 2])));
    assert!(!book.register_with_generator(0, 7, "annex_everything", None, Some(&[3, 3])));

    assert_eq!(book.expire_due(10), vec![(0, 7, "take_state_focus".to_owned())]);
    assert!(book.register_with_generator(0, 7, "take_state_focus", Some(30), Some(&[5])));
    assert_eq!(book.rows[0][1].expire_day, Some(30));
    assert_eq!(book.rows[0][1].generator, Some(vec![5]), "a re-acquired right stores its new generator");
}

#[test]
fn wargoal_book_typed_removal_spares_other_kinds_and_consume_clears_all() {
    let mut book = WargoalBook::new(1);
    book.register(0, 7, "take_state", Some(160));
    book.register(0, 7, "annex_everything", None);
    // `remove_wargoal = { type = take_state }` takes only that kind.
    assert_eq!(book.remove_kind(0, 7, "take_state"), vec!["take_state".to_owned()]);
    assert!(book.manages(0, 7));
    assert!(book.remove_kind(0, 7, "take_state").is_empty());
    assert!(book.remove_kind(0, 7, "not_registered").is_empty());
    // Using the goal in a war consumes whatever remains.
    assert!(book.remove_target(0, 7));
    assert!(!book.remove_target(0, 7));
    assert!(!book.manages(0, 7));
}

#[test]
fn wargoal_book_empty_and_explicit_legacy_rights_have_distinct_semantics() {
    let book = WargoalBook::new(4);
    assert!(book.is_empty());
    assert!(!book.manages(0, 7));
    let mut migrated = book.clone();
    assert!(migrated.register_untyped(0, 7));
    assert!(migrated.rows.iter().all(Vec::is_empty));
    assert!(!migrated.is_empty());
    assert!(migrated.expire_due(u32::MAX).is_empty());
    assert!(migrated.manages(0, 7));
    assert!(migrated.clear_owner(0));
    assert!(migrated.is_empty());
}
#[test]
fn wargoal_book_untyped_permanent_survives_typed_expiry_removal_and_save() {
    let mut book = WargoalBook::new(3);
    assert!(book.register_untyped(0, 7));
    assert!(book.register(0, 7, "take_state", Some(160)));
    assert!(book.register(0, 7, "take_state_focus", Some(830)));
    assert!(book.manages(0, 7));
    assert!(book.has_typed(0, 7) && book.has_untyped(0, 7));
    let mut write = aoww_core::save::Bin::writer();
    write.header(&mut aoww_core::save::Header::default());
    write.item(&mut book);
    let bytes = write.written().unwrap();
    let mut restored = WargoalBook::default();
    let mut read = aoww_core::save::Bin::reader(bytes.clone());
    read.header(&mut aoww_core::save::Header::default());
    read.item(&mut restored);
    read.done().unwrap();
    assert_eq!(restored, book);
    let mut write = aoww_core::save::Bin::writer();
    write.header(&mut aoww_core::save::Header::default());
    write.item(&mut restored);
    assert_eq!(write.written().unwrap(), bytes);
    for state in [&mut book, &mut restored] {
        assert_eq!(state.expire_due(160), vec![(0, 7, "take_state".into())]);
        assert!(state.manages(0, 7));
        assert_eq!(state.remove_kind(0, 7, "take_state_focus"), vec!["take_state_focus".to_owned()]);
        assert!(!state.has_typed(0, 7));
        assert!(state.has_untyped(0, 7) && state.manages(0, 7));
        assert!(state.expire_due(u32::MAX).is_empty());
        assert!(state.remove_kind(0, 7, "unknown_original_kind").is_empty());
        assert!(state.manages(0, 7));
        assert!(state.remove_target(0, 7));
        assert!(!state.remove_target(0, 7));
        assert!(!state.manages(0, 7) && state.is_empty());
    }
    assert_eq!(restored, book);
    let mut only_expiry = WargoalBook::new(1);
    only_expiry.register_untyped(0, 7);
    only_expiry.register(0, 7, "take_state", Some(160));
    assert_eq!(only_expiry.expire_due(160), vec![(0, 7, "take_state".into())]);
    assert!(only_expiry.manages(0, 7));
    assert!(only_expiry.expire_due(160).is_empty());
}

#[test]
fn wargoal_book_country_and_target_cleanup_clear_typed_and_untyped_rights() {
    let mut book = WargoalBook::new(4);
    book.register_untyped(0, 1);
    book.register(0, 1, "take_state", Some(60));
    book.register_untyped(1, 2);
    book.register(1, 2, "annex_everything", None);
    book.register_untyped(2, 1);
    book.register(2, 1, "take_state_focus", Some(730));
    book.register_untyped(2, 3);
    book.register(2, 3, "take_state", Some(60));
    assert!(book.clear_country(1));
    assert!(book.rows[1].is_empty() && book.untyped[1].is_empty());
    assert!(!book.manages(0, 1) && !book.manages(2, 1));
    assert!(book.manages(2, 3), "unrelated owner/target rights survive country cleanup");
    let before = book.clone();
    assert!(!book.clear_country(99));
    assert_eq!(book, before);
    assert!(book.remove_target_everywhere(3));
    assert!(book.is_empty());
    assert!(!book.remove_target_everywhere(3));
}

#[test]
fn wargoal_expiry_checked_day_addition_rejects_overflow_without_permanent_fallback() {
    let table = native_table();
    assert_eq!(wargoal_expire_day(&table, "take_state", u32::MAX - 60), Ok(Some(u32::MAX)));
    assert!(wargoal_expire_day(&table, "take_state", u32::MAX - 59).is_err());
    assert!(wargoal_expire_day(&table, "take_state_focus", u32::MAX).is_err());
    assert_eq!(wargoal_expire_day(&table, "annex_everything", u32::MAX), Ok(None));
    assert_eq!(wargoal_expire_day(&table, "unknown_native_type", u32::MAX), Ok(None));
    let invalid = vec![aoww_core::game_data::WargoalType { id: "zero".into(), expire_days: Some(0) }];
    assert!(wargoal_expire_day(&invalid, "zero", 0).is_err());
    let mut book = WargoalBook::new(1);
    let before = book.clone();
    assert!(!book.register(0, 7, "", None));
    assert!(!book.register(0, 7, "take_state", Some(0)));
    assert!(!book.register_untyped(0, aoww_core::sim::NONE));
    assert_eq!(book, before);
}

#[test]
fn wargoal_book_malformed_reader_is_structurally_atomic() {
    fn raw(rows: Vec<Vec<WargoalEntry>>, untyped: Vec<Vec<u16>>) -> Vec<u8> {
        let mut rows = rows;
        let mut untyped = untyped;
        let mut write = aoww_core::save::Bin::writer();
        write.vec(&mut rows);
        write.vec(&mut untyped);
        write.written().unwrap()
    }
    let entry = |target, kind: &str, expire_day| WargoalEntry { target, kind: kind.into(), expire_day, generator: None };
    let payloads = [
        raw(vec![vec![entry(9, "take_state", Some(60)), entry(7, "take_state", Some(60))]], vec![vec![]]),
        raw(vec![vec![entry(7, "take_state", None), entry(7, "take_state", Some(60))]], vec![vec![]]),
        raw(vec![vec![entry(7, "", None)]], vec![vec![]]),
        raw(vec![vec![entry(7, "take_state", Some(0))]], vec![vec![]]),
        raw(vec![vec![]], vec![vec![7, 7]]),
        raw(vec![vec![]], vec![vec![9, 7]]),
        raw(vec![vec![]], vec![vec![aoww_core::sim::NONE]]),
        raw(vec![vec![]], vec![]),
    ];
    let mut seed = WargoalBook::new(2);
    seed.register_untyped(0, 1);
    seed.register(0, 1, "annex_everything", None);
    for payload in payloads {
        let mut reader = aoww_core::save::Bin::reader(payload);
        let mut destination = seed.clone();
        reader.item(&mut destination);
        assert!(reader.done().is_err());
        assert_eq!(destination, seed, "bad structural payload must not replace a valid book");
    }
    let mut valid = seed.clone();
    let mut writer = aoww_core::save::Bin::writer();
    writer.item(&mut valid);
    let mut truncated = writer.written().unwrap();
    truncated.pop();
    let mut reader = aoww_core::save::Bin::reader(truncated);
    let mut destination = seed.clone();
    reader.item(&mut destination);
    assert!(reader.done().is_err());
    assert_eq!(destination, seed);
}
