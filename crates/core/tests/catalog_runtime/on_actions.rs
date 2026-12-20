use aoww_core::on_actions::OnActionDef;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn the_war_on_actions_load_merged_across_files() {
    let Some((world, _)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    for name in [
        "on_war_relation_added",
        "on_war",
        "on_civil_war_end",
        "on_civil_war_end_before_annexation",
        "on_capitulation_immediate",
        "on_uncapitulation",
    ] {
        assert!(world.st.on_actions.get(name).is_some(), "{name} loads");
    }
    // on_civil_war_end is defined across several on_action files and the
    // loader merges the repeated definitions into one entry (its event
    // references live inside effect blocks, not in the events list).
    assert!(
        world.st.on_actions.get("on_civil_war_end").map(|a| !a.effects.is_empty()).unwrap_or(false),
        "the merged on_civil_war_end keeps its effect blocks"
    );
}

#[test]
fn weighted_random_events_pick_one_entry_and_zero_means_nothing() {
    let (mut world, _data) = crate::testkit::world(crate::sim::WarMode::None);
    {
        let st = std::sync::Arc::make_mut(&mut world.st);
        let events = std::sync::Arc::make_mut(&mut st.events);
        for id in ["pick.a", "pick.b"] {
            events.events.push(crate::events::EventDef {
                id: id.into(),
                news: false,
                state: false,
                leader: false,
                once_marker: String::new(),
                random_tag: None,
                trigger: None,
                mtth: None,
                triggered_only: true,
                fire_only_once: false,
                title: String::new(),
                desc: String::new(),
                picture: None,
                hidden: true,
                immediate: None,
                after: None,
                options: Vec::new(),
            });
        }
        events.insert("pick.a".into(), 0);
        events.insert("pick.b".into(), 1);
        let defaults = OnActionDef::default();
        let action = OnActionDef { random_events: vec![(100, "pick.a".into()), (100, "pick.b".into()), (200, "0".into())], ..defaults };
        std::sync::Arc::make_mut(&mut st.on_actions).actions.insert("on_pick".into(), action);
    }
    // The weighted pick schedules like a script-fired event: the hourly
    // queue, at the reference's declared delay (none here: due this hour).
    crate::sim::world_decisions::fire_on_action(&mut world, "on_pick", 0, crate::sim::NONE);
    let first: Vec<_> = world.event_queue.pending_hourly_events.iter().map(|&(_, e, _, _)| e).collect();
    world.event_queue.pending_hourly_events.clear();
    crate::sim::world_decisions::fire_on_action(&mut world, "on_pick", 0, crate::sim::NONE);
    let second: Vec<_> = world.event_queue.pending_hourly_events.iter().map(|&(_, e, _, _)| e).collect();
    assert_eq!(second, first, "the same day and country repeat the same pick");
    // Across days the weights 100 + 100 versus 200 must produce both an
    // event and the nothing outcome.
    let (mut event_days, mut empty_days) = (0u32, 0u32);
    for day in 0..160u32 {
        world.day = day;
        let before = world.event_queue.pending_hourly_events.len();
        crate::sim::world_decisions::fire_on_action(&mut world, "on_pick", 0, crate::sim::NONE);
        if world.event_queue.pending_hourly_events.len() > before { event_days += 1 } else { empty_days += 1 }
    }
    assert!(event_days > 0 && empty_days > 0, "both outcomes occur, got {event_days} event days");
    assert!(world.event_queue.pending_hourly_events.iter().all(|&(_, e, _, _)| e == 0 || e == 1), "only listed events schedule");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn the_justifying_pulse_and_the_ace_duel_load_their_weights() {
    let Some((world, _)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let pulse = &world.st.on_actions.get("on_justifying_wargoal_pulse").unwrap().random_events;
    assert_eq!(pulse.len(), 20, "19 war_justification events plus the nothing weight");
    assert_eq!(pulse.iter().filter(|(_, id)| id == "0").count(), 1, "the vanilla nothing idiom is kept");
    assert_eq!(pulse.iter().map(|(w, _)| *w).sum::<u32>(), 18900, "19 events at 100 plus the 17000 nothing weight");
    let aces = &world.st.on_actions.get("on_aces_killed_each_other").unwrap().random_events;
    assert_eq!(aces, &[(100, "aces_killed_each_other.1".into())]);
}
