use super::*;
fn loc(language: &str) -> crate::assets::loc::Loc {
    crate::assets::loc::Loc {
        language: language.into(),
        entries: std::collections::HashMap::from([
            ("GER".into(), "Germany".into()),
            ("POL".into(), "Poland".into()),
            ("title".into(), "[From.GetName] / [ROOT.GetName] / [THIS.GetName] / [GER.GetName]".into()),
        ]),
    }
}
#[test]
fn shared_event_scope_titles_and_localized_safe_fallbacks() {
    let (_, data) = crate::testkit::coastal_world(crate::sim::WarMode::None);
    let player = data.tag("GER").unwrap();
    let from = data.tag("POL").unwrap();
    let mut loc = loc("l_english");
    assert_eq!(event_ui::resolve_scoped(&loc, &data, player, from, "title"), "Poland / Germany / Germany / Germany");
    assert_eq!(safe_scoped_title(&loc, &data, player, from, "title").as_deref(), Some("Poland / Germany / Germany / Germany"));
    let state = 0;
    loc.entries.insert(format!("STATE_{}", data.states[state].id), "Known state".into());
    loc.entries.insert("state_title".into(), "[FROM.GetName] answered".into());
    assert_eq!(event_ui::resolve_scoped(&loc, &data, player, 0x8000, "state_title"), "Known state answered");
    assert_eq!(safe_scoped_title(&loc, &data, player, 0x8000, "state_title").as_deref(), Some("Known state answered"));
    assert!(safe_scoped_title(&loc, &data, player, u16::MAX, "title").is_none());
    assert!(safe_scoped_title(&loc, &data, player, 0xfffe, "title").is_none());
    for raw in ["[From.GetName", "[From.Unknown]", "[Mystery.GetName]", "[nested[From.GetName]", "raw ]", "$MISSING$"] {
        loc.entries.insert("bad".into(), raw.into());
        assert!(safe_scoped_title(&loc, &data, player, from, "bad").is_none(), "{raw}");
    }
    assert!(safe_scoped_title(&loc, &data, player, from, "missing_title").is_none());
    assert_eq!(answered_news(&loc, None), "Event resolved");
    assert_eq!(answered_news(&loc, Some("Poland replied")), "Event “Poland replied”");
    loc.language = "l_simp_chinese".into();
    loc.entries.insert("GER".into(), "德国".into());
    loc.entries.insert("POL".into(), "波兰".into());
    loc.entries.insert("title".into(), "[From.GetName]的回应".into());
    let title = safe_scoped_title(&loc, &data, player, from, "title").unwrap();
    assert_eq!(title, "波兰的回应");
    assert_eq!(answered_news(&loc, Some(&title)), "事件「波兰的回应」");
    assert_eq!(answered_news(&loc, None), "事件已回應");
    assert_eq!(answered_news(&loc, Some("[From.GetName]")), "事件已回應");
}
#[test]
fn event_news_requires_unique_local_ticket_with_exact_context() {
    use crate::{country_ai::Event, runner::EventChoiceContext};
    let c = EventChoiceContext { owner: 0, event: 7, from: 1, option: 2, day: 4, revision: 3 };
    let proof = (12, c);
    let answer = || Event::EventAnswered { country: 0, event: 7, option: 2, day: 4 };
    assert_eq!(select_answer_context(Some(proof), &[proof], &[answer()], 0, 4, false), Some(c));
    assert!(select_answer_context(None, &[proof], &[answer()], 0, 4, false).is_none());
    assert!(select_answer_context(Some(proof), &[], &[answer()], 0, 4, false).is_none());
    assert!(select_answer_context(Some(proof), &[proof, proof], &[answer()], 0, 4, false).is_none());
    assert!(select_answer_context(Some(proof), &[proof], &[answer(), answer()], 0, 4, false).is_none());
    assert!(select_answer_context(Some(proof), &[proof], &[answer()], 1, 4, false).is_none());
    assert!(select_answer_context(Some(proof), &[proof], &[answer()], 0, 5, false).is_none());
    assert!(select_answer_context(Some(proof), &[proof], &[answer()], 0, 4, true).is_none());
    for changed in [
        EventChoiceContext { event: 8, ..c },
        EventChoiceContext { option: 1, ..c },
        EventChoiceContext { day: 5, ..c },
        EventChoiceContext { from: 2, ..c },
        EventChoiceContext { revision: 4, ..c },
    ] {
        assert!(select_answer_context(Some(proof), &[(12, changed)], &[answer()], 0, 4, false).is_none());
    }
    for wrong in [
        Event::EventAnswered { country: 0, event: 8, option: 2, day: 4 },
        Event::EventAnswered { country: 0, event: 7, option: 1, day: 4 },
        Event::EventAnswered { country: 0, event: 7, option: 2, day: 5 },
    ] {
        assert!(select_answer_context(Some(proof), &[proof], &[wrong], 0, 4, false).is_none());
    }
}

#[test]
fn autosave_follows_crossed_intervals_even_when_snapshots_skip_days() {
    use super::crossed_autosave_boundary as due;
    assert!(due(29, 31, 30));
    assert!(due(29, 30, 30));
    assert!(due(29, 91, 30));
    assert!(!due(30, 31, 30));
    assert!(!due(30, 30, 30));
    assert!(!due(31, 1, 30));
    assert!(!due(29, 30, 0));
}
