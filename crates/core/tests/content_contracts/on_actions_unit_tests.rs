use aoww_core::pdx;
use aoww_core::testkit::steps::fire_periodic_on_actions;
use aoww_core::{
    on_actions::OnActionDef,
    pdx::{Script, ScriptValue},
};

#[test]
fn fire_on_action_schedules_a_body_level_event_key() {
    // This dataset writes on_action event keys nested inside effect blocks, but
    // the body-level form is valid schema; this pins the read and the wiring.
    let (mut world, _data) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    {
        let st = std::sync::Arc::make_mut(&mut world.st);
        let events = std::sync::Arc::make_mut(&mut st.events);
        events.events.push(aoww_core::events::EventDef {
            id: "body.level.1".into(),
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
        events.insert("body.level.1".into(), 0);
        let mut action = OnActionDef::default();
        action.events.push(ScriptValue::Block(Script::from_block(&pdx::parse("id = body.level.1 hours = 3").0, &Default::default())));
        std::sync::Arc::make_mut(&mut st.on_actions).actions.insert("on_startup".into(), action);
    }
    aoww_core::sim::world_decisions::fire_on_action(&mut world, "on_startup", 0, aoww_core::sim::NONE);
    assert_eq!(world.event_queue.pending_hourly_events.len(), 1);
    assert_eq!(world.event_queue.pending_hourly_events[0].0, 3, "hours = 3 goes on the hourly queue");
}

#[test]
fn fire_on_action_delivers_a_zero_delay_block_form_event_on_the_day_queue() {
    let (mut world, _data) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    {
        let st = std::sync::Arc::make_mut(&mut world.st);
        let events = std::sync::Arc::make_mut(&mut st.events);
        events.events.push(aoww_core::events::EventDef {
            id: "zero.delay.1".into(),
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
        events.insert("zero.delay.1".into(), 0);
        let mut action = OnActionDef::default();
        action.events.push(ScriptValue::Block(Script::from_block(&pdx::parse("id = zero.delay.1").0, &Default::default())));
        std::sync::Arc::make_mut(&mut st.on_actions).actions.insert("on_startup".into(), action);
    }
    aoww_core::sim::world_decisions::fire_on_action(&mut world, "on_startup", 0, aoww_core::sim::NONE);
    assert!(world.event_queue.pending_hourly_events.is_empty(), "no delay keys: the historical day queue applies");
    assert_eq!(world.event_queue.pending_events.len(), 1);
    assert_eq!(world.event_queue.pending_events[0], (world.day, 0, 0, aoww_core::sim::NONE));
}

#[test]
fn periodic_pulses_fire_daily_and_on_the_week_and_month_anchors() {
    let (mut world, _data) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    let tag = world.st.tags[0].to_ascii_lowercase();
    {
        let st = std::sync::Arc::make_mut(&mut world.st);
        let events = std::sync::Arc::make_mut(&mut st.events);
        for id in ["pulse.daily", "pulse.weekly", "pulse.monthly"] {
            events.events.push(aoww_core::events::EventDef {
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
        events.insert("pulse.daily".into(), 0);
        events.insert("pulse.weekly".into(), 1);
        events.insert("pulse.monthly".into(), 2);
        let mut actions = std::sync::Arc::make_mut(&mut st.on_actions).actions.clone();
        let action = |events: Vec<ScriptValue>| {
            let defaults = OnActionDef::default();
            OnActionDef { events, ..defaults }
        };
        actions.insert(format!("on_daily_{tag}"), action(vec![ScriptValue::Scalar("pulse.daily".into())]));
        actions.insert(format!("on_weekly_{tag}"), action(vec![ScriptValue::Scalar("pulse.weekly".into())]));
        actions.insert(
            format!("on_monthly_{tag}"),
            action(vec![ScriptValue::Block(Script::from_block(&pdx::parse("id = pulse.monthly days = 2").0, &Default::default()))]),
        );
        std::sync::Arc::make_mut(&mut st.on_actions).actions = actions;
    }
    // Day 0 = 1936.1.1: the daily, weekly and monthly anchors all land.
    fire_periodic_on_actions(&mut world);
    assert!(world.event_queue.pending_events.iter().any(|&(_, e, c, _)| e == 0 && c == 0), "daily pulse fired");
    assert!(world.event_queue.pending_events.iter().any(|&(_, e, _, _)| e == 1), "weekly pulse fired on day 0");
    assert_eq!(
        world.event_queue.pending_hourly_events.iter().filter(|&&(_, e, c, _)| e == 2 && c == 0).count(),
        1,
        "the monthly delayed block goes on the hourly queue"
    );
    // Day 3: neither anchor; only the daily pulse fires again.
    let (day_queue, hourly) = (world.event_queue.pending_events.len(), world.event_queue.pending_hourly_events.len());
    world.day = 3;
    fire_periodic_on_actions(&mut world);
    assert_eq!(world.event_queue.pending_events.len(), day_queue + 1);
    assert_eq!(world.event_queue.pending_hourly_events.len(), hourly, "no weekly or monthly refire on day 3");
    world.day = 7;
    fire_periodic_on_actions(&mut world);
    assert_eq!(world.event_queue.pending_events.iter().filter(|&&(_, e, _, _)| e == 1).count(), 2, "weekly refires on day 7");
    world.day = 31; // 1936.2.1
    let hourly = world.event_queue.pending_hourly_events.len();
    fire_periodic_on_actions(&mut world);
    assert_eq!(world.event_queue.pending_hourly_events.len(), hourly + 1, "monthly fires again on 1936.2.1");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn the_monthly_jap_pulse_loads_and_gates_its_imperial_influence_events() {
    let Some((mut world, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let jap = data.tag("JAP").unwrap();
    // The 22 imperial-influence references live inside a gated effect: the
    // factions must be tier 3 first, so the month's first day schedules
    // nothing for JAP yet — the wiring is the tag-suffixed lookup itself.
    assert!(world.st.on_actions.get("on_monthly_jap").is_some(), "the merged JAP monthly pulse loads");
    fire_periodic_on_actions(&mut world);
    assert_eq!(
        world.event_queue.pending_hourly_events.iter().filter(|&&(_, _, c, _)| c == jap).count(),
        0,
        "day 0: the imperial-faction gate holds, so the pulse schedules nothing yet"
    );
    assert!(
        world.event_queue.pending_hourly_events.iter().all(|&(_, e, _, _)| {
            let id = &world.st.events.events[e as usize].id;
            !id.starts_with("SEA_imperial_influence_events.")
        }),
        "no imperial-influence event escapes its gate"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn default_startup_does_not_fragment_germany() {
    let Some((mut world, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let before = world.state_owner.iter().filter(|&&owner| owner == ger).count();
    aoww_core::sim::world_decisions::fire_on_action(&mut world, "on_startup", 0, aoww_core::sim::NONE);
    aoww_core::sim::world_day::step_day(&mut world);
    assert!(world.alive[ger as usize]);
    assert_eq!(world.state_owner.iter().filter(|&&owner| owner == ger).count(), before);
}
