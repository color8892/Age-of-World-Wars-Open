use super::*;

#[test]
fn parses_on_actions() {
    let text = r#"
        on_actions = {
            on_declare_war = {
                effect = {
                    set_global_flag = test_war
                }
                events = { test_event.1 }
            }
        }
        "#;
    let (root, _) = pdx::parse(text);
    let mut data = OnActionsData::default();
    append_root(&mut data, &root);
    assert!(data.get("on_declare_war").is_some());
    assert_eq!(scalars(&data.get("on_declare_war").unwrap().events), ["test_event.1"]);
}

/// The event ids an action carries, whether it listed them or wrote a direct key.
fn scalars(values: &[ScriptValue]) -> Vec<String> {
    values
        .iter()
        .filter_map(|v| match v {
            ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => Some(s.clone()),
            ScriptValue::Block(b) => b.get_str("id").map(str::to_owned),
        })
        .collect()
}

#[test]
fn reads_direct_event_keys_and_keeps_their_delay_fields() {
    let text = r#"
        on_actions = {
            on_startup = {
                country_event = { id = direct.1 days = 1 }
                news_event = direct.2
                state_event = { id = state.1 trigger_for = controller }
                unit_leader_event = { id = leader.1 }
            }
        }
        "#;
    let (root, _) = pdx::parse(text);
    let mut data = OnActionsData::default();
    append_root(&mut data, &root);
    let action = data.get("on_startup").unwrap();
    assert_eq!(scalars(&action.events), ["direct.1", "direct.2"]);
    assert_eq!(scalars(&action.state_events), ["state.1"]);
    assert_eq!(scalars(&action.leader_events), ["leader.1"]);
    // The delay fields survive for the scheduler.
    let ScriptValue::Block(block) = &action.events[0] else { panic!("block form kept") };
    assert_eq!(block.get_str("days"), Some("1"));
}

#[test]
fn combines_repeated_on_actions_and_effects() {
    let (root, _) = pdx::parse(
        "on_actions = { on_startup = { effect = { a = yes } effect = { b = yes } events = { one.1 } } } on_actions = { on_startup = { events = { two.1 } } }",
    );
    let mut data = OnActionsData::default();
    append_root(&mut data, &root);
    let action = data.get("on_startup").unwrap();
    assert_eq!(action.effects.len(), 2);
    assert_eq!(scalars(&action.events), ["one.1", "two.1"]);
}
