use super::*;
use crate::view::economy_ui::{NavalFleetPolicyView, NavalPortPolicyView};

#[test]
fn naval_policy_ui_separates_port_and_fleet_priorities_and_requires_scuttle_confirmation() {
    let panel = NavalPolicyPanel {
        owner: 0,
        revision: 9,
        ports: vec![NavalPortPolicyView { port: 3, priority: 1, enabled: true }],
        fleets: vec![NavalFleetPolicyView {
            fleet: 8,
            priority: 0,
            split: false,
            aggression: 2,
            aggression_error: None,
            readiness_error: None,
        }],
        scuttle_refits: vec![(12, "Ship".into())],
    };
    let mut confirmation = None;
    assert!(matches!(
        click(&panel, "navpol_port_3_2", &mut confirmation).unwrap().unwrap().action,
        Action::NavyPortRepair { port: 3, priority: 2, enabled: true }
    ));
    assert!(click(&panel, "navpol_port_3_3", &mut confirmation).is_err());
    assert!(matches!(
        click(&panel, "navpol_fleet_8_3", &mut confirmation).unwrap().unwrap().action,
        Action::FleetRepairPolicy { fleet_id: 8, priority: 3, split: false }
    ));
    assert!(matches!(
        click(&panel, "navpol_fleet_split_8", &mut confirmation).unwrap().unwrap().action,
        Action::FleetRepairPolicy { fleet_id: 8, priority: 0, split: true }
    ));
    assert!(click(&panel, "navpol_scuttle_confirm_12", &mut confirmation).is_err());
    assert!(click(&panel, "navpol_scuttle_12", &mut confirmation).unwrap().is_none());
    assert_eq!(confirmation, Some(12));
    assert!(matches!(
        click(&panel, "navpol_scuttle_confirm_12", &mut confirmation).unwrap().unwrap().action,
        Action::NavyRefitScuttle { id: 12 }
    ));
    click(&panel, "navpol_scuttle_cancel", &mut confirmation).unwrap();
    assert_eq!(confirmation, None);
    assert!(click(&panel, "navpol_port_999_0", &mut confirmation).is_err());
    for level in 0..=4 {
        assert!(matches!(click(&panel, &format!("navpol_aggression_8_{level}"), &mut confirmation).unwrap().unwrap().action,
                Action::FleetAggression { fleet_id: 8, level: selected } if selected == level));
    }
    assert!(click(&panel, "navpol_aggression_8_5", &mut confirmation).is_err());
    assert!(click(&panel, "navpol_aggression_999_2", &mut confirmation).is_err());
    let mut locked = panel.clone();
    locked.fleets[0].aggression_error = Some("refit detachment remains reserved".into());
    assert!(click(&locked, "navpol_aggression_8_2", &mut confirmation).unwrap_err().contains("refit"));
    let loc = Loc { language: "english".into(), entries: Default::default() };
    assert_eq!(fleet_rows(&panel, 8, &loc).iter().filter(|(id, _)| id.starts_with("navpol_aggression_")).count(), 5);
    assert!(!fleet_rows(&locked, 8, &loc).iter().any(|(id, _)| id.starts_with("navpol_aggression_")));
}
