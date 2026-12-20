use super::*;

#[test]
fn research_round_trips_without_the_aggregates() {
    let mut s = ResearchState {
        researched: vec![vec![true, false]],
        research_slots: vec![3],
        current_research: vec![vec![Some((1, 20, 90)), None]],
        research_bonuses: vec![vec![ResearchBonus { bonus: 0.5, uses: 1, technologies: vec!["radar".into()], categories: vec![] }]],
        tech_manual: vec![true],
        tech_research_speed: vec![0.1],
        ..ResearchState::default()
    };
    let mut w = Bin::writer();
    s.state(&mut w, 1);
    let mut back = ResearchState::default();
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r, 1);
    r.done().unwrap();
    assert!(back.tech_research_speed.is_empty());
    back.tech_research_speed = s.tech_research_speed.clone();
    assert_eq!(back, s);
}

#[test]
fn research_slot_edits_skip_missing_countries_and_slots() {
    let mut s = ResearchState {
        current_research: vec![vec![Some((1, 2, 3))]],
        research_bonuses: vec![vec![
            ResearchBonus { uses: 2, ..ResearchBonus::default() },
            ResearchBonus { uses: 1, ..ResearchBonus::default() },
        ]],
        tech_manual: vec![false],
        ..ResearchState::default()
    };
    assert!(s.set_tech_manual(0) && !s.set_tech_manual(1));
    assert_eq!(s.tech_manual, vec![true]);
    s.set_research_slot(0, 2, (9, 0, 9));
    s.ensure_research_slot(0, 2);
    s.ensure_research_slot(0, 1);
    s.ensure_research_slot(1, 0);
    s.set_research_slot(0, 2, (4, 0, 5));
    assert_eq!(s.current_research, vec![vec![Some((1, 2, 3)), None, Some((4, 0, 5))]]);
    assert_eq!(s.take_research_slot(0, 0), Some((1, 2, 3)));
    assert_eq!(s.take_research_slot(0, 0), None);
    assert_eq!(s.take_research_slot(0, 7), None);
    s.spend_research_bonus(0, 1);
    s.spend_research_bonus(0, 0);
    s.spend_research_bonus(0, 5);
    s.spend_research_bonus(1, 0);
    assert_eq!(s.research_bonuses.first().map(|b| b.iter().map(|x| x.uses).collect::<Vec<_>>()), Some(vec![1]));
}
