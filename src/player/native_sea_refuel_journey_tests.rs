//! Native OOB identities/geometry/stockpiles; formal player commands, no GUI/device.
use super::*;
use crate::naval_ship_runtime::ShipStatus;
use crate::sim::{NavalMission, WarMode};
use std::collections::BTreeSet;

fn execute(w: &mut World, rt: &mut Runtime, owner: u16, id: &str, action: Action) -> (ActionRequest, Value) {
    let request = ActionRequest { command_id: id.into(), player_revision: rt.revision, action };
    let receipt = rt.execute(w, owner, &request).expect("real player preflight/apply must accept the native order");
    assert_eq!(receipt["accepted"], true);
    (request, receipt)
}
fn full_bytes(w: &World) -> Vec<u8> {
    let path = crate::testkit::TempSave::new("native-sea-refuel");
    crate::sim::save_state::save_to(w, &path).expect("complete current Header writer must accept actual native journey");
    crate::save::read(&path).expect("read complete Header and state")
}
fn reload(w: &World) -> World {
    let before = full_bytes(w);
    let mut loaded = w.clone();
    crate::testkit::load_complete(&mut loaded, before.clone()).expect("complete Header reader validates the native journey");
    let after = full_bytes(&loaded);
    assert!(before == after, "Header roundtrip bytes differ: before={} after={}", before.len(), after.len());
    loaded
}
fn same(a: &World, b: &World) {
    assert_eq!(crate::sim::world_day::checksum(a), crate::sim::world_day::checksum(b));
    let left = full_bytes(a);
    let right = full_bytes(b);
    assert!(left == right, "entire current Header/state bytes differ1/8: left={} right={}", left.len(), right.len());
}
fn positions(w: &World, owner: u16, ids: &BTreeSet<u64>) -> Vec<crate::view::navy::NavalShipPositionView> {
    let rows = crate::query::app::naval_ship_positions(&crate::query::RULES, w, owner)
        .into_iter()
        .filter(|s| ids.contains(&s.ship))
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), ids.len(), "all selected native hull identities must remain in the owned projection");
    rows
}
fn voyage(w: &World, owner: u16, id: u64) -> crate::sim::SeaRefuelVoyage {
    crate::sim::sea_refuel::sea_refuel_voyages(w, CountryId(owner))
        .into_iter()
        .find(|v| v.id == id)
        .expect("actual launched voyage identity must survive")
}
fn conserved(v: &crate::sim::SeaRefuelVoyage) {
    assert_eq!(v.loaded_micro as u128, v.cargo_micro as u128 + v.delivered_micro as u128 + v.lost_micro as u128 + v.returned_micro as u128);
    assert_eq!(v.initial_convoys as u64, v.convoys as u64 + v.lost_convoys as u64 + v.released_convoys as u64);
}
#[test]
fn native_oob_mission_player_refuel_delivery_return_and_header_one_eight() {
    let (mut w, _) = crate::testkit::real_world(WarMode::None).expect("installed native map/OOB/all-DLC world required, never skip");
    let owner = w.st.tags.iter().position(|t| t == "ENG").expect("native ENG actor required") as u16;
    let oob_ids = w.naval.runtime.active_ships().filter(|s| s.owner == owner).map(|s| s.id.0).collect::<BTreeSet<_>>();
    assert!(!oob_ids.is_empty(), "actual native OOB must contain live ENG hulls");
    w.session.human_country = Some(owner); // Session ownership only; no actor/resource/map injection.
    // A normal full scheduler day establishes real supply and physical OOB cursors.
    // Calendar, naval speed, routes, buffers, native stocks and port/rail levels are untouched.
    let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let p8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    p1.install(|| crate::sim::world_day::try_step_day(&mut w)).expect("native preparation day must resolve actual inputs");
    assert!(
        w.pools.fuel[owner as usize] > 0 && w.pools.convoys[owner as usize] > 0,
        "use actual native national stocks, never top up a failed premise"
    );
    let physical = crate::query::app::naval_ship_positions(&crate::query::RULES, &w, owner);
    let mut choices = Vec::new();
    for fleet in w.naval.fleet_registry.fleets.iter().filter(|f| f.owner == owner) {
        let Some(&runtime) = w.naval.fleets.get(&fleet.id) else {
            continue;
        };
        let Some(counts) = w.naval.runtime.fleet_counts(runtime) else {
            continue;
        };
        if (fleet.capitals, fleet.screens, fleet.submarines) != (counts.capitals, counts.screens, counts.submarines) {
            continue;
        }
        let members = w.naval.runtime.active_ships().filter(|s| s.fleet == Some(runtime)).collect::<Vec<_>>();
        if members.is_empty()
            || members.iter().any(|s| s.owner != owner || s.status != ShipStatus::Available || s.hp <= 0.0 || !oob_ids.contains(&s.id.0))
        {
            continue;
        }
        let source = fleet.base_prov;
        if w.controller.get(source as usize).map(|c| c.raw()) != Some(owner)
            || w.st.naval_bases.get(source as usize).copied().unwrap_or(0) == 0
        {
            continue;
        }
        if members.iter().any(|s| !physical.iter().any(|p| p.ship == s.id.0 && p.physical_port == Some(source))) {
            continue;
        }
        let panel = crate::sim::sea_refuel::sea_refuel_panel(&w, CountryId(owner), fleet.id, None, 1).expect("owned native panel query");
        if !panel.capacity_resolved || panel.capacity_micro == 0 || !panel.ports.iter().any(|p| p.province == source && p.refusal.is_none())
        {
            continue;
        }
        for (offset, &sea) in w.st.map.neighbors(source as usize).iter().enumerate() {
            let zone = w.st.prov_sea_zone[sea as usize];
            if w.st.map.defs[sea as usize].kind != crate::map::ProvKind::Sea || zone as usize >= w.st.num_sea_zones {
                continue;
            }
            let distance = w.st.map.adj_len_m[w.st.map.adj_start[source as usize] as usize + offset];
            choices.push((distance, members.len(), fleet.id, source, zone));
        }
    }
    choices.sort_unstable();
    let &(edge_m, _, fleet, source, zone) = choices.first().unwrap_or_else(||panic!("native named available supplied/docked OOB fleet needs adjacent real sea zone; no fallback: original_oob={} owned_fleets={} fuel={} convoys={} day={}",oob_ids.len(),w.naval.fleet_registry.fleets.iter().filter(|f|f.owner == owner).count(),w.pools.fuel[owner as usize],w.pools.convoys[owner as usize],w.day));
    assert!(edge_m > 0 && edge_m <= 200_000, "bounded nearby native mission edge required, actual metres={edge_m}");
    let runtime_fleet = w.naval.fleets[&fleet];
    let ids = w.naval.runtime.active_ships().filter(|s| s.fleet == Some(runtime_fleet)).map(|s| s.id.0).collect::<BTreeSet<_>>();
    assert!(ids.is_subset(&oob_ids));
    let mut rt = Runtime::from_world(&w);
    execute(&mut w, &mut rt, owner, "native-mission", Action::FleetMission { fleet_id: fleet, mission: "patrol".into(), zone: Some(zone) });
    let ordered = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet && f.owner == owner).unwrap();
    assert_eq!(
        (ordered.mission, ordered.target_zone),
        (NavalMission::Patrol, Some(zone)),
        "receipt must actually route SetFleetMission into World"
    );
    p1.install(|| crate::sim::world_day::try_step_day(&mut w)).expect("normal scheduler must physically sail the native mission");
    let at_sea = positions(&w, owner, &ids);
    assert!(at_sea.iter().all(|p|p.position.is_some_and(|at|w.st.map.defs[at as usize].kind == crate::map::ProvKind::Sea) && p.physical_port.is_none()),
        "native hulls must really depart their port; count={} first6={:?}",at_sea.len(),at_sea.iter().take(6).collect::<Vec<_>>());
    let before_quote = crate::testkit::world_bytes(&w);
    let panel = crate::sim::sea_refuel::sea_refuel_panel(&w, CountryId(owner), fleet, Some(source), 1)
        .expect("owned quote/panel must resolve actual native recipient");
    let quote = panel.quote.unwrap_or_else(|| {
        panic!(
            "actual native quote must be admissible: refusal={:?}, capacity={} stored={} source={source} fleet={fleet}",
            panel.refusal, panel.capacity_micro, panel.stored_micro
        )
    });
    assert!(quote.fuel_micro > 0 && quote.fuel_micro <= 1_000_000 && quote.convoys > 0);
    assert!(quote.distance_m > 0 && quote.eta_hours <= 12, "bounded real convoy route required; quote={quote:?}");
    assert!(before_quote == crate::testkit::world_bytes(&w), "quote is a pure owned query");
    let national_before = crate::query::airport_fuel::panel(&crate::query::RULES, &w, owner).national_available_micro;
    let (request, receipt) = execute(
        &mut w,
        &mut rt,
        owner,
        "native-sea-refuel",
        Action::FleetRefuel { fleet_id: fleet, source_port: source, fuel: 1, expected: Some(quote.clone()) },
    );
    let national_after = crate::query::airport_fuel::panel(&crate::query::RULES, &w, owner).national_available_micro;
    assert_eq!(
        national_before.checked_sub(national_after),
        Some(quote.fuel_micro),
        "accepted action must actually debit exact native national fuel"
    );
    let other = (0..w.st.n_countries as u16).find(|&c| c != owner).unwrap();
    assert!(
        crate::sim::sea_refuel::sea_refuel_panel(&w, CountryId(other), fleet, Some(source), 1).is_err(),
        "foreign caller must not get this owned task force panel"
    );
    let launched = crate::sim::sea_refuel::sea_refuel_voyages(&w, CountryId(owner))
        .into_iter()
        .find(|v| v.fleet == fleet && v.finished_hour.is_none())
        .expect("receipt must create actual physical cargo");
    assert_eq!(
        (launched.runtime_fleet, launched.source_port, launched.loaded_micro, launched.initial_convoys),
        (runtime_fleet.0, source, quote.fuel_micro, quote.convoys)
    );
    assert!(launched.route.len() >= 2 && launched.progress_mm == 0 && launched.finished_hour.is_none());
    conserved(&launched);
    let id = launched.id;
    let after = crate::testkit::world_bytes(&w);
    assert_eq!(rt.execute(&mut w, owner, &request).unwrap(), receipt);
    assert!(after == crate::testkit::world_bytes(&w), "retry must not debit or launch twice");
    let rows = query(&w, owner, rt.revision, &Query { topic: "sea_refuel".into(), ..Default::default() }, None).unwrap();
    assert!(
        rows["items"].as_array().unwrap().iter().any(|r| r["id"] == id && r["fleet"] == fleet && r["loaded_micro"] == quote.fuel_micro)
    );
    let mut loaded = reload(&w);
    let mut fresh = Runtime::from_world(&loaded);
    let restored_before = crate::testkit::world_bytes(&loaded);
    assert_eq!(fresh.execute(&mut loaded, owner, &request).unwrap(), receipt);
    assert!(
        restored_before == crate::testkit::world_bytes(&loaded),
        "Header-loaded retry must replay the saved receipt without a second debit"
    );
    same(&w, &loaded);
    for _ in 0..2 {
        p1.install(|| crate::sim::world_day::try_step_day(&mut w)).expect("native delivery/return full scheduler1");
        p8.install(|| crate::sim::world_day::try_step_day(&mut loaded)).expect("native delivery/return full scheduler8");
        same(&w, &loaded);
        conserved(&voyage(&w, owner, id));
        if voyage(&w, owner, id).finished_hour.is_some() {
            break;
        }
    }
    let done = voyage(&w, owner, id);
    assert!(
        done.finished_hour.is_some() && done.delivered_micro == done.loaded_micro && done.delivered_micro > 0,
        "actual cargo must transfer and physically return within48h; voyage={done:?}"
    );
    assert_eq!(
        (done.cargo_micro, done.lost_micro, done.returned_micro, done.convoys, done.released_convoys),
        (0, 0, 0, 0, done.initial_convoys)
    );
    assert!(
        done.returning && done.route.last() == Some(&source) && done.leg as usize + 1 == done.route.len() && done.progress_mm == 0,
        "release requires a real completed return to supplier, not just a delivered flag"
    );
    // Formal ordinary Hold returns the native task force as well as the supply convoy.
    let mut left_rt = Runtime::from_world(&w);
    let mut right_rt = Runtime::from_world(&loaded);
    let (hold, left_receipt) = execute(&mut w, &mut left_rt, owner, "native-return", Action::FleetHold { fleet_id: fleet, stay: false });
    assert_eq!(right_rt.execute(&mut loaded, owner, &hold).unwrap(), left_receipt);
    for _ in 0..2 {
        p1.install(|| crate::sim::world_day::try_step_day(&mut w)).expect("native fleet return full scheduler1");
        p8.install(|| crate::sim::world_day::try_step_day(&mut loaded)).expect("native fleet return full scheduler8");
        same(&w, &loaded);
        if positions(&w, owner, &ids).iter().all(|p| p.physical_port.is_some()) {
            break;
        }
    }
    let home = positions(&w, owner, &ids);
    assert!(
        home.iter().all(|p| p.physical_port.is_some() && p.status == "docked"),
        "actual native hulls must finish ordinary Hold at a real port; count={} first6={:?}",
        home.len(),
        home.iter().take(6).collect::<Vec<_>>()
    );
    let final_loaded = reload(&loaded);
    same(&w, &final_loaded);
}
