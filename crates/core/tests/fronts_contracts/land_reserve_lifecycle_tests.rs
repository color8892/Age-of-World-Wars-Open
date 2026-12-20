//! Live division removal must retire its previous-hour reserve identity before save.
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::steps::declare_war;
use std::sync::Arc;

fn save_and_reload(w: &mut World, fresh: &mut World, label: &str) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path =
        std::env::temp_dir()
            .join(format!("aoww-land-reserve-{label}-{}-{}.sav", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed),));
    let checksum = aoww_core::sim::world_day::checksum(w);
    let payload = aoww_core::testkit::world_bytes(w);
    aoww_core::sim::save_state::save_to(w, &path).expect("live reserve identities permit a full save");
    assert_eq!(aoww_core::sim::world_day::checksum(w), checksum, "save writer is pure");
    aoww_core::sim::save_state::load_from(fresh, &path).expect("fresh world restores full Header save");
    assert_eq!(aoww_core::sim::world_day::checksum(fresh), checksum);
    assert_eq!(aoww_core::testkit::world_bytes(fresh), payload);
    std::fs::remove_file(path).unwrap();
}

fn add_reserve_at(w: &mut World, division: u32, province: u32) {
    w.army_command.land_reserve_front = vec![(division, province)];
    w.army_command.land_reserve_battles = vec![province];
    aoww_sim_land::land_reserves::reconcile_land_reserves(w);
    assert!(w.army_command.land_reserve_front.contains(&(division, province)));
}

#[test]
fn launched_division_raid_reconciles_its_live_battle_reserve_before_full_save() {
    let (mut w, unit, source, target) = aoww_core::testkit::raid::world();
    declare_war(&mut w, CountryId(0), CountryId(1));
    let battle =
        w.st.map.neighbors(source as usize).iter().copied().find(|&p| w.st.land[p as usize]).expect("source has an adjacent land province");
    // Model a real occupied front next to the raid staging air base. The reserve
    // identity is validated against the live division and current war before launch.
    w.controller[battle as usize] = aoww_types::CountryId(1);
    let defender = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), battle, DivisionKind::Infantry, 0);
    let defender_id = defender.id;
    w.divisions.push(defender);
    w.army_command.land_reserve_front = vec![(unit.id, battle), (defender_id, battle)];
    w.army_command.land_reserve_front.sort_unstable();
    w.army_command.land_reserve_battles = vec![battle];
    aoww_sim_land::land_reserves::reconcile_land_reserves(&mut w);
    assert_eq!(w.army_command.land_reserve_front.len(), 2, "both sides have live identities at the front");
    let (mut fresh, _, _, _) = aoww_core::testkit::raid::world();
    save_and_reload(&mut w, &mut fresh, "raid-before-launch");

    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    aoww_core::testkit::raid::prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    assert!(!w.divisions.iter().any(|d| d.id == unit.id));
    assert!(w.army_command.land_reserve_front.is_empty(), "the no-longer-active battle loses both stale previous-hour entries");
    assert_eq!(w.army_command.land_reserve_battles, vec![battle], "the live battle's province remains recorded");

    save_and_reload(&mut w, &mut fresh, "raid");
    assert!(fresh.war.conflicts.active_raids.iter().any(|r| r.id == id && r.division.as_ref().is_some_and(|d| d.id == unit.id)));
    assert!(!fresh.army_command.land_reserve_front.iter().any(|&(division, _)| division == unit.id));
}

#[test]
fn ordinary_capitulation_clears_destroyed_division_reserve_before_save() {
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let (cols, rows) = (12, 6);
    declare_war(&mut w, CountryId(0), CountryId(1));
    let battle = w.capital[0];
    let defeated = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), battle.raw(), DivisionKind::Infantry, 0);
    let id = defeated.id;
    w.divisions.push(defeated);
    w.controller.fill(aoww_types::CountryId(1));
    add_reserve_at(&mut w, id, battle.raw());
    w.capital[0] = aoww_types::ProvinceId(u32::MAX);

    check_capitulations(&mut w);
    assert!(!w.alive[0], "the defeated country follows the ordinary annexation path");
    assert!(w.divisions.iter().find(|d| d.id == id).is_some_and(|d| d.strength == 0));
    assert!(!w.army_command.land_reserve_front.iter().any(|&(division, _)| division == id));

    let mut fresh = aoww_core::sim::new_world(std::sync::Arc::new(aoww_core::testkit::grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    save_and_reload(&mut w, &mut fresh, "annexation");
}

#[test]
fn exile_escape_clears_removed_reserve_id_before_full_save() {
    const TAGS: [&str; 4] = ["GER", "FRA", "ENG", "USA"];
    const GER: u16 = 0;
    const FRA: u16 = 1;
    const ENG: u16 = 2;
    let (cols, rows) = (24, 6);
    let data = aoww_core::testkit::grid_data(cols, rows, &TAGS, 2, 2);
    let mut w = aoww_core::sim::new_world(std::sync::Arc::new(aoww_core::testkit::grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    for c in [FRA, ENG, 3] {
        w.diplomacy.factions.leader[c as usize] = Some(ENG);
        declare_war(&mut w, CountryId(GER), CountryId(c));
    }
    w.day = 700;
    w.war.war_since[FRA as usize] = 0;
    for controller in &mut w.controller {
        if *controller == FRA {
            *controller = aoww_types::CountryId(GER);
        }
    }
    let battle = w.capital[FRA as usize];
    let reserved = aoww_core::testkit::equipment::new_division(&mut w, CountryId(FRA), battle.raw(), DivisionKind::Infantry, 0);
    let id = reserved.id;
    w.divisions.retain(|d| d.owner != FRA);
    w.divisions.push(reserved);
    for _ in 0..19 {
        let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(FRA), battle.raw(), DivisionKind::Infantry, 0);
        w.divisions.push(d);
    }
    add_reserve_at(&mut w, id, battle.raw());

    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(ENG), "the defeated faction member follows exile escape");
    assert!(!w.divisions.iter().any(|d| d.id == id), "the escaping division leaves the live army");
    assert!(w.people.exile.escapes.iter().any(|e| e.division.id == id));
    assert!(!w.army_command.land_reserve_front.iter().any(|&(division, _)| division == id));

    let mut fresh = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    save_and_reload(&mut w, &mut fresh, "exile");
    assert!(fresh.people.exile.escapes.iter().any(|e| e.division.id == id));
    assert!(!fresh.army_command.land_reserve_front.iter().any(|&(division, _)| division == id));
}
