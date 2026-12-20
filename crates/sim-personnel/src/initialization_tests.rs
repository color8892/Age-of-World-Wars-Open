use super::{aircraft, fleet, fuel, starting_law};
use aoww_country::pools::ConscriptionLaw;
fn conscription_law(tables: &crate::start_tables::StartTables, tag: &str) -> ConscriptionLaw {
    starting_law(&[], tables.get(tag).and_then(|t| t.conscription))
}

#[test]
fn named_countries_use_their_own_tables() {
    let t = crate::start_tables::StartTables::builtin();
    assert_eq!(aircraft(&t, "GER", true, 0), (800, 400));
    assert_eq!(fuel(&t, "USA", true), (1_500_000, 1_500_000));
    assert_eq!(fleet(&t, "ENG", true, 0, 0), (150, 50, 1000));
    assert_eq!(conscription_law(&t, "USA"), ConscriptionLaw::DisarmedNation);
    assert_eq!(conscription_law(&t, "ENG"), ConscriptionLaw::VolunteerOnly);
    assert_eq!(conscription_law(&t, "XXX"), ConscriptionLaw::LimitedConscription);
    // a table without the tag leaves the size rules
    let none = crate::start_tables::StartTables::default();
    assert_eq!(aircraft(&none, "GER", true, 0), (300, 150));
    assert_eq!(fuel(&none, "GER", false), (200_000, 100_000));
    assert_eq!(fleet(&none, "GER", false, 0, 0), (0, 0, 0));
}

#[test]
fn other_majors_share_a_default() {
    let none = crate::start_tables::StartTables::default();
    assert_eq!(aircraft(&none, "XXX", true, 50), (300, 150));
    assert_eq!(fuel(&none, "XXX", true), (400_000, 200_000));
    assert_eq!(fleet(&none, "XXX", true, 9, 9), (20, 15, 100));
}

#[test]
fn minors_scale_with_their_industry_and_docks() {
    let none = crate::start_tables::StartTables::default();
    assert_eq!(aircraft(&none, "XXX", false, 0), (0, 0));
    assert_eq!(aircraft(&none, "XXX", false, 5), (40, 20));
    assert_eq!(aircraft(&none, "XXX", false, 1000), (150, 80), "capped");
    assert_eq!(fuel(&none, "XXX", false), (200_000, 100_000));
    assert_eq!(fleet(&none, "XXX", false, 0, 0), (0, 0, 0));
    assert_eq!(fleet(&none, "XXX", false, 3, 0), (6, 3, 30));
    assert_eq!(fleet(&none, "XXX", false, 0, 40), (0, 0, 40), "history convoys without docks");
    assert_eq!(fleet(&none, "XXX", false, 3, 100), (6, 3, 100));
}
