use crate::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::transfer_route_to;
use aoww_core::testkit::scenarios::repair_navigation_valid;
use aoww_data::map::ProvKind;
use aoww_sim_naval_air::naval_transfer_voyages::NavalTransferPosition;
use aoww_sim_naval_air::naval_transfer_voyages::NavalTransferVoyage;
use aoww_sim_naval_air::naval_transfer_voyages::naval_transfer_positions_equal;
use aoww_sim_naval_air::naval_transfer_voyages::transfer_edge_mm;
use aoww_sim_naval_air::naval_transfer_voyages::transfer_meeting_distance;
use aoww_sim_naval_air::naval_transfer_voyages::transfer_replace_route;

fn edge() -> (World, u32, u32, u64) {
    let (w, _) = crate::testkit::coastal_world(WarMode::None);
    let (a, b) =
        w.st.map
            .defs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.kind == ProvKind::Sea)
            .find_map(|(a, _)| {
                w.st.map.neighbors(a).iter().copied().find(|&b| w.st.map.defs[b as usize].kind == ProvKind::Sea).map(|b| (a as u32, b))
            })
            .unwrap();
    let length = transfer_edge_mm(&w.st.map, a, b).unwrap();
    (w, a, b, length)
}

#[test]
fn transfer_reverse_edge_meeting_caps_at_exact_fraction_without_loop() {
    let (w, a, b, length) = edge();
    let target = NavalTransferPosition { route: vec![a, b], progress_mm: length / 3, ..Default::default() };
    let route = transfer_route_to(&w, CountryId(0), b, &target).unwrap();
    assert_eq!(route, vec![b, a]);
    let mut v = NavalTransferVoyage { route, progress_mm: 1, ..Default::default() };
    assert_eq!(transfer_meeting_distance(&w, &v, &target), Some(length - length / 3 - 1));
    v.progress_mm = length - length / 3;
    assert!(naval_transfer_positions_equal(&w, &v.cursor(), &target));
    v.progress_mm -= 1;
    assert!(!naval_transfer_positions_equal(&w, &v.cursor(), &target));
}

#[test]
fn transfer_entered_edge_replan_preserves_progress_and_only_prefix_may_repeat() {
    let (w, a, b, length) = edge();
    let mut v = NavalTransferVoyage { route: vec![a, b], progress_mm: length / 2, ..Default::default() };
    transfer_replace_route(&mut v, vec![b, a]);
    assert_eq!(v.route, vec![a, b, a]);
    assert_eq!(v.progress_mm, length / 2);
    assert!(repair_navigation_valid(&w, &v.route, v.leg, v.progress_mm));
    assert!(!repair_navigation_valid(&w, &v.route, v.leg, 0));
    assert!(!repair_navigation_valid(&w, &[a, b, a, b], 0, length / 2));
}
