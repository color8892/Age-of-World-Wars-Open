use crate::query::app::next_available_medal;
use aoww_core::sim::WarMode;
use aoww_core::unit_medals::UnitMedal;

#[test]
fn next_available_medal_returns_first_unawarded_and_skips_awarded() {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).unit_medals).medals =
        vec![UnitMedal { id: "medal_zero".into(), ..Default::default() }, UnitMedal { id: "medal_one".into(), ..Default::default() }];
    w.people.unit_medals_awarded.clear();

    assert_eq!(next_available_medal(&aoww::query::RULES, &w, 0, 1), Some(0));

    w.people.unit_medals_awarded.push((1, 0));
    assert_eq!(next_available_medal(&aoww::query::RULES, &w, 0, 1), Some(1));
    assert_eq!(next_available_medal(&aoww::query::RULES, &w, 0, 2), Some(0));

    w.people.unit_medals_awarded.push((1, 1));
    assert_eq!(next_available_medal(&aoww::query::RULES, &w, 0, 1), None);

    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).unit_medals).medals.clear();
    assert_eq!(next_available_medal(&aoww::query::RULES, &w, 0, 2), None);
}
