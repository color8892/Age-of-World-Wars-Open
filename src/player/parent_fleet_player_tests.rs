use super::*;
use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::WarMode;
use serde_json::{Value, json};
use std::sync::Arc;

fn fixture() -> (World, u32, u32) {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.session.human_country = Some(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "parent_json_hull".into(),
        HullDef {
            name: "parent_json_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: std::collections::BTreeMap::from([
                ("build_cost_ic".into(), 20.0),
                ("max_strength".into(), 100.0),
                ("naval_speed".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 2;
    let mut fleets = Vec::new();
    for n in 0..2 {
        let ship = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "parent_json_hull".into(),
                variant: None,
                name: format!("Parent test hull {n}"),
                fleet: None,
                home_port: Some(port),
                hp: 100.0,
                hp_max: 100.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap()
            .0;
        w.pools.ships[0] += 1;
        fleets.push(aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap());
    }
    (w, fleets[0], fleets[1])
}
fn request(id: &str, revision: u64, action: Value) -> ActionRequest {
    serde_json::from_value(json!({"command_id":id,"player_revision":revision,"action":action})).unwrap()
}
fn fleets(w: &World, owner: u16, revision: u64) -> Value {
    query(w, owner, revision, &Query { topic: "fleets".into(), ..Default::default() }, None).unwrap()
}
fn parent_rows(value: &Value) -> Vec<Value> {
    value["items"].as_array().unwrap().iter().filter(|r| r["kind"] == "parent_fleet").cloned().collect()
}

#[test]
fn parent_fleet_player_create_rename_reassign_and_empty_cleanup_use_taskforce_ids() {
    let (mut w, first_tf, second_tf) = fixture();
    let mut rt = Runtime::default();
    let create = request("parent-create-a", 0, json!({"kind":"parent_fleet_create","name":"Kriegsmarine","taskforces":[first_tf]}));
    let receipt = rt.execute(&mut w, 0, &create).unwrap();
    assert_eq!(receipt["accepted"], true);
    let rows = fleets(&w, 0, rt.revision);
    let a = parent_rows(&rows).into_iter().find(|r| r["name"] == "Kriegsmarine").unwrap();
    let parent = a["parent_id"].as_u64().unwrap() as u32;
    assert_eq!(a["taskforce_ids"], json!([first_tf]));
    assert!(
        rows["items"].as_array().unwrap().iter().any(|r| r["kind"] == "fleet" && r["id"] == json!(first_tf)),
        "physical TF row remains separately addressable"
    );

    let rename = request("parent-rename-a", rt.revision, json!({"kind":"parent_fleet_rename","parent":parent,"name":"Home Fleet"}));
    rt.execute(&mut w, 0, &rename).unwrap();
    let create_b =
        request("parent-create-b", rt.revision, json!({"kind":"parent_fleet_create","name":"Detached Group","taskforces":[second_tf]}));
    rt.execute(&mut w, 0, &create_b).unwrap();
    let reassign =
        request("parent-reassign-b", rt.revision, json!({"kind":"parent_fleet_reassign","parent":parent,"taskforces":[second_tf]}));
    rt.execute(&mut w, 0, &reassign).unwrap();
    let rows = parent_rows(&fleets(&w, 0, rt.revision));
    assert_eq!(rows.len(), 1, "reassigning the old parent's last TF cleans up that now-empty parent");
    assert_eq!(rows[0]["parent_id"], json!(parent));
    assert_eq!(rows[0]["name"], "Home Fleet");
    assert_eq!(rows[0]["taskforce_ids"], json!([first_tf, second_tf]));
}

#[test]
fn parent_fleet_player_owner_query_never_exposes_foreign_names_admirals_or_children() {
    let (mut w, tf, _) = fixture();
    aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Private Kriegsmarine", &[tf]).unwrap();
    let own = fleets(&w, 0, 0);
    let foreign = fleets(&w, 1, 0);
    assert_eq!(parent_rows(&own).len(), 1);
    assert!(parent_rows(&foreign).is_empty());
    let serialized = foreign.to_string();
    assert!(!serialized.contains("Private Kriegsmarine"));
    assert!(!serialized.contains(&format!("\"taskforce_ids\":[{tf}]")));
}

#[test]
fn parent_fleet_player_refused_stale_unknown_and_empty_create_actions_are_atomic() {
    let (mut w, tf, _) = fixture();
    let mut rt = Runtime::default();
    let invalid = [
        request("parent-empty", 0, json!({"kind":"parent_fleet_create","name":"Empty","taskforces":[]})),
        request("parent-unknown-tf", 0, json!({"kind":"parent_fleet_create","name":"Missing","taskforces":[u32::MAX]})),
    ];
    for req in invalid {
        let before = crate::testkit::world_bytes(&w);
        let sum = aoww_core::sim::world_day::checksum(&w);
        let rev = rt.revision;
        assert!(rt.execute(&mut w, 0, &req).is_err());
        assert_eq!(crate::testkit::world_bytes(&w), before);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), sum);
        assert_eq!(rt.revision, rev);
    }
    let good = request("parent-create", 0, json!({"kind":"parent_fleet_create","name":"Group","taskforces":[tf]}));
    rt.execute(&mut w, 0, &good).unwrap();
    let stale = request("parent-stale", 0, json!({"kind":"parent_fleet_rename","parent":0,"name":"Stale"}));
    let before = crate::testkit::world_bytes(&w);
    let sum = aoww_core::sim::world_day::checksum(&w);
    let rev = rt.revision;
    assert!(rt.execute(&mut w, 0, &stale).is_err());
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), sum);
    assert_eq!(rt.revision, rev);
    assert!(serde_json::from_value::<Action>(json!({"kind":"parent_fleet_remove","parent":0,"fleet_id":tf})).is_err());
}

#[test]
fn parent_fleet_player_receipts_and_owner_projection_survive_independent_fresh_header_load() {
    let (mut w, tf, _) = fixture();
    let mut rt = Runtime::default();
    let create = request("parent-save-create", 0, json!({"kind":"parent_fleet_create","name":"Saved parent","taskforces":[tf]}));
    let receipt = rt.execute(&mut w, 0, &create).unwrap();
    let before = crate::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let path = crate::testkit::TempSave::new("parent-fleet-app");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    let mut resumed = Runtime::from_world(&loaded);
    assert_eq!(resumed.execute(&mut loaded, 0, &create).unwrap(), receipt, "exact retry returns saved receipt");
    assert_eq!(parent_rows(&fleets(&loaded, 0, resumed.revision))[0]["taskforce_ids"], json!([tf]));
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
}

#[test]
fn parent_fleet_player_projects_exact_skill_sources_unknowns_and_no_foreign_parent() {
    let (mut w, tf, _) = fixture();
    let ch = w.people.character_data.characters.len() as u32;
    let chars = Arc::make_mut(&mut w.people.character_data);
    chars.navy_skills.extend_script("leader_attack_skills = { 10 = { type = navy modifier = { naval_damage_factor = 0.50 } } }");
    chars.by_id.insert("JSON_ADMIRAL".into(), ch);
    chars.characters.push(crate::characters::Character {
        id: "JSON_ADMIRAL".into(),
        name: "JSON Admiral".into(),
        navy_leader: Some(crate::characters::Leader {
            rank: "navy_leader".into(),
            attack_skill: 10,
            defense_skill: 6,
            ..Default::default()
        }),
        ..Default::default()
    });
    w.people.characters[0].insert("JSON_ADMIRAL".into());
    let p = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Skill test", &[tf]).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), p, Some(ch)).unwrap();
    let rows = parent_rows(&fleets(&w, 0, 0));
    assert!((rows[0]["ordinary_admiral_skills"]["naval_damage_factor"].as_f64().unwrap() - 0.50).abs() < 1e-6);
    assert!(rows[0]["ordinary_admiral_skills"]["naval_defense_factor"].is_null());
    assert_eq!(rows[0]["ordinary_admiral_skills"]["scope"], "actual named taskforce members");
    let panel = crate::query::naval_organization::panel(&crate::query::RULES, &w, 0);
    assert_eq!(panel.parents[0].damage_bonus, Some("+50.0%".into()));
    assert!(panel.parents[0].defense_bonus.is_none());
    assert!(parent_rows(&fleets(&w, 1, 0)).is_empty());
}

#[test]
fn parent_fleet_player_projects_live_trait_values_unknowns_and_owner_scope() {
    let (mut w, tf, _) = fixture();
    let id = w.people.character_data.characters.len() as u32;
    let chars = Arc::make_mut(&mut w.people.character_data);
    chars.navy_traits.extend_script("leader_traits = { bold = { type = navy modifier = { naval_damage_factor = 0.05 naval_speed_factor = 0.1 } } spotter = { type = navy modifier = { spotting_chance = 0.1 } } }");
    chars.by_id.insert("TRAIT_JSON_ADMIRAL".into(), id);
    chars.characters.push(crate::characters::Character {
        id: "TRAIT_JSON_ADMIRAL".into(),
        name: "Trait Admiral".into(),
        navy_leader: Some(crate::characters::Leader {
            rank: "navy_leader".into(),
            traits: vec!["bold".into(), "missing".into(), "spotter".into()],
            ..Default::default()
        }),
        ..Default::default()
    });
    w.people.characters[0].insert("TRAIT_JSON_ADMIRAL".into());
    let parent = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Traits", &[tf]).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), parent, Some(id)).unwrap();
    let rows = parent_rows(&fleets(&w, 0, 0));
    let traits = &rows[0]["ordinary_admiral_traits"];
    assert!((traits["modifiers"]["naval_damage_factor"].as_f64().unwrap() - 0.05).abs() < 1e-6);
    assert_eq!(traits["applied_traits"], json!(["bold"]));
    assert_eq!(traits["unknown_traits"], json!(["missing"]));
    assert_eq!(traits["unsupported_normal_modifiers"], json!(["spotter.spotting_chance"]));
    let panel = crate::query::naval_organization::panel(&crate::query::RULES, &w, 0);
    assert_eq!(panel.parents[0].trait_status, Some((1, 2)));
    assert!(panel.parents[0].trait_bonuses.contains(&("naval_speed_factor".into(), "+10.0%".into())));
    assert!(parent_rows(&fleets(&w, 1, 0)).is_empty());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), parent, None).unwrap();
    assert!(parent_rows(&fleets(&w, 0, 0))[0]["ordinary_admiral_traits"].is_null());
}
