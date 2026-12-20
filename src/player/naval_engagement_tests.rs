use super::*;
use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::ShipDraft;
use crate::player::{ActionRequest, Runtime};
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn naval_engagement_player_query_refusal_checkpoint_and_exact_replay() {
    let (mut w, _) = crate::testkit::coastal_world(crate::sim::WarMode::None);
    w.session.human_country = Some(0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = Default::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "policy_hull".into(),
        HullDef {
            name: "policy_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("naval_speed".into(), 10.0)]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "policy_hull".into(),
            variant: None,
            name: "Policy ship".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[0] += 1;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship.0]).unwrap();
    let mut runtime = Runtime::from_world(&w);
    let before = crate::testkit::world_bytes(&w);
    let invalid = ActionRequest {
        command_id: "invalid-engagement".into(),
        player_revision: runtime.revision,
        action: Action::FleetAggression { fleet_id: fleet, level: 5 },
    };
    assert!(runtime.execute(&mut w, 0, &invalid).unwrap_err().contains("0..4"));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let foreign = ActionRequest {
        command_id: "foreign-engagement".into(),
        player_revision: runtime.revision,
        action: Action::FleetAggression { fleet_id: u32::MAX, level: 4 },
    };
    assert!(runtime.execute(&mut w, 0, &foreign).is_err());
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let request = ActionRequest {
        command_id: "engagement-policy".into(),
        player_revision: runtime.revision,
        action: Action::FleetAggression { fleet_id: fleet, level: 4 },
    };
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    let rows = query(&w, 0);
    let policy = rows.iter().find(|r| r["kind"] == "fleet_engagement_policy" && r["fleet_id"] == fleet).unwrap();
    assert_eq!(policy["level"], 4);
    assert_eq!(policy["available"], true);
    assert!(query(&w, 1).iter().all(|r| r["kind"] != "fleet_engagement_policy" || r["fleet_id"] != fleet));
    let path = crate::testkit::TempSave::new("player-engagement");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut restarted = Runtime::from_world(&restored);
    crate::testkit::assert_world_unchanged!(restored, assert_eq!(restarted.execute(&mut restored, 0, &request).unwrap(), receipt));
    assert_eq!(query(&restored, 0), rows);
}
