use super::*;
use crate::view::presentation::NavalShipView;

fn fixture_yard(ids: &[u64]) -> NavalYardView {
    NavalYardView {
        dockyards: 10,
        daily_used: 0,
        repair_limit: 10,
        ports: vec![(20, 2), (30, 3)],
        designs: Vec::new(),
        work: Vec::new(),
        ships: ids
            .iter()
            .map(|&id| NavalShipView {
                id,
                name: format!("Ship {id}"),
                hull: "destroyer".into(),
                variant: None,
                hp: 80.0,
                hp_max: 100.0,
                port: Some(20),
                status: "ready".into(),
                repair_paused: false,
                repair_dockyards: 0,
                experience: 0.0,
                experience_level: 0,
                training_max: 0.3,
                support: Default::default(),
            })
            .collect(),
    }
}

#[test]
fn fleet_editor_ui_arbitrary_selection_creates_at_chosen_port_and_transfers_to_each_destination() {
    let yard = fixture_yard(&[4, 8, 99]);
    let fleets = vec![(10, 20), (11, 30)];
    let mut state = FleetEditorUi::default();
    for id in [99, 4, 8] {
        assert!(click(&mut state, &yard, &fleets, &format!("fleet_editor_ship_{id}")).unwrap().is_none());
    }
    click(&mut state, &yard, &fleets, "fleet_editor_ship_8").unwrap();
    assert_eq!(state.ships.iter().copied().collect::<Vec<_>>(), vec![4, 99]);
    click(&mut state, &yard, &fleets, "fleet_editor_mode").unwrap();
    click(&mut state, &yard, &fleets, "fleet_editor_destination").unwrap();
    assert_eq!(state.port, Some(20));
    click(&mut state, &yard, &fleets, "fleet_editor_destination").unwrap();
    assert_eq!(state.port, Some(30));
    assert!(matches!(click(&mut state,&yard,&fleets,"fleet_editor_submit").unwrap().unwrap(),
            Action::FleetCreate {port:30,ships} if ships==vec![4,99]));
    click(&mut state, &yard, &fleets, "fleet_editor_mode").unwrap();
    assert!(matches!(click(&mut state,&yard,&fleets,"fleet_editor_submit").unwrap().unwrap(),
            Action::FleetTransfer {fleet_id:None,ships} if ships==vec![4,99]));
    for destination in [Some(10), Some(11), None] {
        click(&mut state, &yard, &fleets, "fleet_editor_destination").unwrap();
        assert_eq!(state.destination, destination);
        assert!(matches!(click(&mut state,&yard,&fleets,"fleet_editor_submit").unwrap().unwrap(),
                Action::FleetTransfer {fleet_id,ships} if fleet_id==destination&&ships==vec![4,99]));
    }
}

#[test]
fn fleet_editor_ui_pending_freezes_selection_and_unavailable_ships_are_pruned_before_submission() {
    let yard = fixture_yard(&[4, 8]);
    let mut state = FleetEditorUi { ships: BTreeSet::from([4, 8, 99]), pending: true, ..Default::default() };
    for id in ["fleet_editor_ship_4", "fleet_editor_mode", "fleet_editor_destination", "fleet_editor_submit"] {
        assert!(click(&mut state, &yard, &[(10, 20)], id).unwrap().is_none());
    }
    assert_eq!(state.ships, BTreeSet::from([4, 8, 99]));
    assert!(!state.create);
    assert_eq!(state.destination, None);
    state.pending = false;
    assert!(matches!(click(&mut state,&yard,&[],"fleet_editor_submit").unwrap().unwrap(),
            Action::FleetTransfer {fleet_id:None,ships} if ships==vec![4,8]));
    assert_eq!(state.ships, BTreeSet::from([4, 8]));
    let empty = fixture_yard(&[]);
    assert!(click(&mut state, &empty, &[], "fleet_editor_submit").is_err());
    assert!(state.ships.is_empty());
    click(&mut state, &yard, &[], "fleet_editor_ship_123456").unwrap();
    assert!(state.ships.is_empty());
    state.create = true;
    state.ships.insert(4);
    let mut no_port = fixture_yard(&[4]);
    no_port.ports.clear();
    assert!(click(&mut state, &no_port, &[], "fleet_editor_submit").is_err());
}
