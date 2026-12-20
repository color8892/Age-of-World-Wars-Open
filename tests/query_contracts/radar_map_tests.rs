use crate::query::app::province_colors;
use crate::view::MapMode;
use aoww_types::NONE;
#[test]
fn radar_map_guards_invalid_and_dead_observers_without_mutation() {
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    w.buildings.state_radar.fill(0);
    w.buildings.state_radar[0] = 1;
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let before = aoww_core::sim::world_day::checksum(&w);
    let none = province_colors(&aoww::query::RULES, &w, &snap, NONE, MapMode::Radar);
    assert!(none.iter().all(|&c| c == 0));
    assert_eq!(none, province_colors(&aoww::query::RULES, &w, &snap, u16::MAX - 1, MapMode::Radar));
    w.alive[0] = false;
    assert_eq!(none, province_colors(&aoww::query::RULES, &w, &snap, 0, MapMode::Radar));
    w.alive[0] = true;
    assert_eq!(before, aoww_core::sim::world_day::checksum(&w));
    assert_eq!(MapMode::Radar.name(), "radar");
    assert_eq!(MapMode::Factions.next(), MapMode::Radar);
}
