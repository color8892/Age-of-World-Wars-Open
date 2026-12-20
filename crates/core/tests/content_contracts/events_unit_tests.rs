use aoww_core::events::{EventData, EventDef, load, parse_event, random_candidate};
use aoww_core::pdx;
use std::collections::HashMap;

#[test]
fn direct_equal_tag_can_filter_random_checks_but_inequality_cannot() {
    let (root, _) = pdx::parse("country_event = { id = test.1 trigger = { original_tag = NOR } mean_time_to_happen = { days = 2 } }");
    let e = parse_event(root.get_block("country_event").unwrap(), &HashMap::new(), "country_event").unwrap();
    assert_eq!(e.random_tag.as_deref(), Some("NOR"));
    let (root, _) = pdx::parse("country_event = { id = test.2 trigger = { tag != GER } mean_time_to_happen = { days = 2 } }");
    let e = parse_event(root.get_block("country_event").unwrap(), &HashMap::new(), "country_event").unwrap();
    assert_eq!(e.random_tag, None);
}

fn one_event(id: &str) -> EventDef {
    let text = format!("country_event = {{ id = {id} trigger = {{ always = yes }} }}");
    let (root, _) = pdx::parse(&text);
    parse_event(root.get_block("country_event").unwrap(), &HashMap::new(), "country_event").unwrap()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn the_real_data_loads_all_four_event_kinds() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let data = load(&dir);
    let (mut country, mut news, mut state, mut leader) = (0u32, 0u32, 0u32, 0u32);
    for e in &data.events {
        if e.state {
            state += 1
        } else if e.leader {
            leader += 1
        } else if e.news {
            news += 1
        } else {
            country += 1
        }
    }
    assert_eq!((country, news, state, leader), (6251, 677, 6, 33), "definition counts per kind");
    assert_eq!(data.events.len(), 6967, "no definition is dropped or duplicated by the load");
    // A state or leader definition must never be polled as a random country event.
    assert_eq!(
        data.random
            .iter()
            .filter(|&&i| {
                let e = &data.events[i as usize];
                e.state || e.leader
            })
            .count(),
        0
    );
}

#[test]
fn only_country_and_news_definitions_enter_the_random_poll() {
    let (root, _) = pdx::parse("state_event = { id = s.1 trigger = { always = yes } mean_time_to_happen = { days = 2 } }");
    let state = parse_event(root.get_block("state_event").unwrap(), &HashMap::new(), "state_event").unwrap();
    assert!(!random_candidate(&state), "a state_event must not be polled per country with FROM unset");
    let (root, _) = pdx::parse("unit_leader_event = { id = l.1 trigger = { always = yes } mean_time_to_happen = { days = 2 } }");
    let leader = parse_event(root.get_block("unit_leader_event").unwrap(), &HashMap::new(), "unit_leader_event").unwrap();
    assert!(!random_candidate(&leader));
    assert!(random_candidate(&one_event("c.1")));
    let mut triggered = one_event("c.2");
    triggered.triggered_only = true;
    assert!(!random_candidate(&triggered));
}

#[test]
fn index_of_folds_case_and_prefers_the_exact_spelling() {
    let mut data = EventData::default();
    data.events.push(one_event("NSB_news.1"));
    data.insert("NSB_news.1".into(), 0);
    assert_eq!(data.index_of("NSB_news.1"), Some(0));
    assert_eq!(data.index_of("nsb_news.1"), Some(0)); // 原版 Poland.txt 的寫法
    assert_eq!(data.index_of("NSB_NEWS.1"), Some(0));
    assert_eq!(data.index_of("nsb_news.2"), None);
    // 只差大小寫的兩份定義：精確拼法優先，折疊表比照 index 取掃描順序最後一份。
    data.events.push(one_event("nsb_news.1"));
    data.insert("nsb_news.1".into(), 1);
    assert_eq!(data.index_of("NSB_news.1"), Some(0));
    assert_eq!(data.index_of("nsb_news.1"), Some(1));
}
