//! Parent identity, physical-force independence, mutation boundaries and old unknown coverage.
use aoww_core::save::Bin;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Fleet;
use aoww_core::sim::PeaceAction;
use aoww_core::sim::PeaceBid;
use aoww_core::sim::PeaceParticipant;
use aoww_core::sim::PeacePending;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::diplomacy::finish_peace_conference;
use aoww_core::testkit::scenarios::clear_naval_organization_country;
use aoww_core::testkit::scenarios::reassign_parent_fleet;
use aoww_core::testkit::scenarios::reconcile_naval_organization;
use aoww_core::testkit::scenarios::remove_only_navy_role;
use aoww_sim_naval_air::naval_organization::naval_organization_valid;
use std::sync::Arc;
fn fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    let ch = aoww_core::characters::Character {
        id: "PARENT_ADMIRAL".into(),
        name: "Admiral".into(),
        navy_leader: Some(aoww_core::characters::Leader { rank: "navy_leader".into(), skill: 3, ..Default::default() }),
        ..Default::default()
    };
    data.characters.by_id.insert(ch.id.clone(), 0);
    data.characters.characters.push(ch);
    data.history[0].recruited_characters.push("PARENT_ADMIRAL".into());
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    w.naval.fleet_registry.fleets = vec![
        Fleet { id: 101, owner: 0, screens: 1, ..Default::default() },
        Fleet { id: 102, owner: 0, screens: 1, ..Default::default() },
        Fleet { id: 103, owner: 1, screens: 1, ..Default::default() },
    ];
    w.pools.ships[0] = 2;
    w.pools.ships[1] = 1;
    w.naval.fleet_registry.next_fleet_id = 105;
    w
}
fn payload(w: &World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut b);
    b.written().map_err(String::from)
}
fn roundtrip(w: &World, mut fresh: World) -> World {
    let p = aoww_core::testkit::TempSave::new("parent-core");
    let sum = aoww_core::sim::world_day::checksum(w);
    let source = w.clone();
    aoww_core::sim::save_state::save_to(&source, &p).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&source), sum);
    aoww_core::sim::save_state::load_from(&mut fresh, &p).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), sum);
    // This helper compares complete current state; old-version rejection has separate witnesses.
    assert!(payload(&fresh).unwrap() == payload(w).unwrap());
    fresh
}
#[test]
fn parent_fleet_commands_keep_taskforces_physical_and_merge_only_explicit_metadata() {
    let mut w = fixture();
    let physical = w.naval.fleet_registry.fleets.clone();
    let a = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Same", &[101]).unwrap();
    let b = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Same", &[102]).unwrap();
    assert_ne!(a, b);
    assert!(aoww_core::sim::naval_organization::naval_parent_hierarchy_known(&w, CountryId(0)));
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RenameParentFleet { owner: CountryId(0), parent: a, name: "Home".into() }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::ReassignParentFleetTaskforces {
            owner: CountryId(0),
            parent: a,
            taskforces: vec![102],
        }),
    );
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0)).len(), 1);
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0))[0].taskforces, vec![101, 102]);
    assert_eq!(w.naval.fleet_registry.fleets, physical);
    assert!(naval_organization_valid(&w));
    let loaded = roundtrip(&w, fixture());
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&loaded, CountryId(0))[0].name, "Home");
}
#[test]
fn parent_fleet_admiral_reassignment_retirement_and_role_removal_clean_immediately() {
    let mut w = fixture();
    let a = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "A", &[101]).unwrap();
    let b = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "B", &[102]).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), a, Some(0)).unwrap();
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), b, Some(0)).unwrap();
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0))[0].admiral, None);
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0))[1].admiral, Some(0));
    assert!(aoww_core::testkit::scenarios::retire_character_fully(&mut w, 0, "PARENT_ADMIRAL"));
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0))[1].admiral, None);
    assert!(naval_organization_valid(&w));
    w.people.characters[0].insert("PARENT_ADMIRAL".into());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), a, Some(0)).unwrap();
    assert!(remove_only_navy_role(&mut w, 0));
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0))[0].admiral, None);
    assert!(naval_organization_valid(&w));
    roundtrip(&w, fixture());
}
#[test]
fn parent_fleet_new_unassigned_taskforce_unknown_capture_and_reset_preserve_physical_ids() {
    let mut w = fixture();
    let p = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "A", &[101, 102]).unwrap();
    assert!(aoww_core::sim::naval_organization::naval_parent_hierarchy_known(&w, CountryId(0)));
    w.naval.fleet_registry.fleets.push(Fleet { id: 104, owner: 0, screens: 1, ..Default::default() });
    assert!(!aoww_core::sim::naval_organization::naval_parent_hierarchy_known(&w, CountryId(0)));
    reassign_parent_fleet(&mut w, CountryId(0), p, &[104]).unwrap();
    assert!(aoww_core::sim::naval_organization::naval_parent_hierarchy_known(&w, CountryId(0)));
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == 101).unwrap().owner = 1;
    reconcile_naval_organization(&mut w);
    assert_eq!(aoww_core::sim::naval_organization::naval_taskforce_parent(&w, 101), None);
    assert!(!aoww_core::sim::naval_organization::naval_parent_hierarchy_known(&w, CountryId(1)));
    clear_naval_organization_country(&mut w, CountryId(0));
    assert!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0)).is_empty());
    assert!(w.naval.fleet_registry.fleets.iter().any(|f| f.id == 104));
    assert!(naval_organization_valid(&w));
}
#[test]
fn parent_fleet_actual_disband_clears_only_departed_child_and_parent_after_last_child() {
    let mut w = fixture();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    for f in &mut w.naval.fleet_registry.fleets {
        if f.owner == 0 {
            f.base_prov = port;
        }
    }
    let parent = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Home", &[101, 102]).unwrap();
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: 101 }),
    );
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0))[0].taskforces, vec![102]);
    assert_eq!(aoww_core::sim::naval_organization::naval_taskforce_parent(&w, 102), Some(parent));
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: 102 }),
    );
    assert!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0)).is_empty());
    assert!(naval_organization_valid(&w));
    assert!(w.naval.fleet_registry.fleets.iter().any(|f| f.owner == 1));
    roundtrip(&w, fixture());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native OOB taskforce reports")]
fn native_parent_fleet_oob_names_and_runtime_links_survive_independent_header_load() {
    let (w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
    let ger = data.tag("GER").unwrap();
    let groups = aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(ger));
    assert!(!groups.is_empty());
    assert!(naval_organization_valid(&w));
    for p in groups {
        assert!(data.naval_oobs[ger as usize].as_ref().unwrap().fleets.iter().any(|f| f.name == p.name));
        assert!(!p.name.trim().is_empty());
        for &tf in &p.taskforces {
            let id = w.naval.fleets[&tf];
            assert_eq!(w.naval.runtime.fleet(id).unwrap().owner, ger);
        }
    }
    let fresh = aoww_core::testkit::real_world(WarMode::None).unwrap().0;
    roundtrip(&w, fresh);
}

#[test]
fn parent_fleet_peace_last_state_loss_clears_dead_owner_before_immediate_save() {
    let mut w = fixture();
    aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Defeated", &[101, 102]).unwrap();
    let survivor = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(1), "Survivor", &[103]).unwrap();
    let bids = w
        .state_owner
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == 0)
        .map(|(state, _)| PeaceBid {
            bidder: 1,
            state: state as u32,
            recipient: 1,
            action: PeaceAction::Take,
            settled: true,
            ..Default::default()
        })
        .collect();
    w.war.peace_pending.push(PeacePending {
        defeated: 0,
        defeated_countries: vec![0],
        participants: vec![PeaceParticipant { country: 1, ..Default::default() }],
        bids,
        ..Default::default()
    });
    finish_peace_conference(&mut w, 0);
    assert!(!w.alive[0]);
    assert!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0)).is_empty());
    assert!(!aoww_core::sim::naval_organization::naval_parent_hierarchy_known(&w, CountryId(0)));
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(1))[0].id, survivor);
    assert!(naval_organization_valid(&w));
    roundtrip(&w, fixture());
}
#[test]
fn parent_fleet_script_annex_drops_defeated_groups_without_reassigning_parent_ids() {
    let mut w = fixture();
    aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Defeated", &[101, 102]).unwrap();
    let survivor = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(1), "Survivor", &[103]).unwrap();
    let (tree, errors) = aoww_core::pdx::parse("annex_country={target=GER}");
    assert!(errors.is_empty());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&tree, &Default::default()), 1);
    assert!(!w.alive[0]);
    assert!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0)).is_empty());
    assert_eq!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(1))[0].id, survivor);
    assert!(naval_organization_valid(&w));
    roundtrip(&w, fixture());
}
#[test]
fn parent_fleet_ai_annex_drops_dead_organization_without_waiting_for_daily_reconcile() {
    let mut w = fixture();
    aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Defeated", &[101, 102]).unwrap();
    aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(1), "Survivor", &[103]).unwrap();
    w.war.peace_conference = false;
    w.wars.declare(0, 1);
    w.controller.fill(aoww_types::CountryId(1));
    check_capitulations(&mut w);
    assert!(!w.alive[0]);
    assert!(aoww_core::sim::naval_organization::naval_parent_fleets(&w, CountryId(0)).is_empty());
    assert!(naval_organization_valid(&w));
    roundtrip(&w, fixture());
}
