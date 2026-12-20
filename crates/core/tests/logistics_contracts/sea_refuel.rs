//! Data-free coverage of the sea-refuel voyage ledger: loss attribution, zone and reservation
//! queries, hourly navigation and settlement, cancel/inherit/clear, panel refusals and the
//! save-section validation. Hull-dependent delivery needs the installed catalog and stays in
//! `sea_refuel_tests`.
use aoww_core::save::Header;
use aoww_core::sim::sea_refuel::clear_sea_refuel_country;
use aoww_core::sim::sea_refuel::inherit_sea_refuel_country;
use aoww_core::sim::sea_refuel::reconcile_sea_refuel_stock_loss;
use aoww_core::sim::sea_refuel::sea_refuel_convoys_in_zone;
use aoww_core::sim::sea_refuel::sea_refuel_hourly_work;
use aoww_core::sim::sea_refuel::sea_refuel_reservations_valid;
use aoww_core::sim::sea_refuel::sea_refuel_reserved_convoys;
use aoww_core::sim::sea_refuel::sink_sea_refuel_convoys;
use aoww_core::sim::{Command, CountryId, Fleet, SeaRefuelCommand, WarMode};
use aoww_core::sim::{SeaRefuelVoyage, World};
use aoww_core::testkit::refuel::advance_sea_refuel_navigation;
use aoww_core::testkit::refuel::apply_sea_refuel;
use aoww_core::testkit::refuel::sea_refuel_quote;
use aoww_core::testkit::refuel::settle_sea_refuel_deliveries;
use aoww_core::testkit::refuel::state_sea_refuel;
use aoww_logistics::fuel as airport_fuel;
use aoww_save::Bin;
use aoww_sim_naval_air::sea_refuel::{MICRO, SeaRefuelRuntime};
use std::sync::Arc;

const SEA_A: u32 = 73;
const SEA_B: u32 = 74;
const SEA_C: u32 = 75;
const PORT: u32 = 61;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.sea_refuel_runtime = Default::default();
    w.pools.convoys.fill(0);
    w.pools.convoys[0] = 50;
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    w.pools.max_fuel.fill(100);
    Arc::make_mut(&mut w.st).naval_bases[PORT as usize] = 1;
    assert_eq!(w.controller[PORT as usize], CountryId(0));
    assert!(aoww_core::sim::air_navy::is_port_of(&w, PORT as usize, CountryId(0)));
    w
}

fn voyage(id: u64, route: &[u32]) -> SeaRefuelVoyage {
    SeaRefuelVoyage {
        id,
        owner: 0,
        source_owner: 0,
        source_tag: "GER".into(),
        fleet: id as u32,
        runtime_fleet: id,
        source_port: PORT,
        route: route.to_vec(),
        range_m: 1_000_000,
        speed_mm_hour: 1000,
        initial_convoys: 10,
        convoys: 10,
        loaded_micro: 10 * MICRO,
        cargo_micro: 10 * MICRO,
        ..Default::default()
    }
}

fn put(w: &mut World, v: SeaRefuelVoyage) -> usize {
    let rt = &mut w.naval.sea_refuel_runtime;
    rt.next_id = rt.next_id.max(v.id);
    rt.voyages.push(v);
    rt.voyages.len() - 1
}

fn voyage_at(w: &World, index: usize) -> &SeaRefuelVoyage {
    &w.naval.sea_refuel_runtime.voyages[index]
}

fn edge_mm(w: &World, from: u32, to: u32) -> u64 {
    let offset = w.st.map.neighbors(from as usize).iter().position(|&p| p == to).unwrap();
    let start = w.st.map.adj_start[from as usize] as usize;
    w.st.map.adj_len_m[start + offset] as u64 * 1000
}

fn cancel(owner: u16, id: u64) -> SeaRefuelCommand {
    SeaRefuelCommand::CancelSeaRefuel { owner: CountryId(owner), id }
}

fn fleet(id: u32, owner: u16) -> Fleet {
    Fleet {
        id,
        owner,
        base_prov: PORT,
        target_zone: None,
        mission: Default::default(),
        capitals: 1,
        screens: 0,
        submarines: 0,
        mission_efficiency: 100,
    }
}

#[test]
fn lose_boats_takes_cargo_proportionally_and_clamps_to_remaining_convoys() {
    let mut v = voyage(1, &[SEA_A]);
    v.cargo_micro = 9_999_999;
    v.loaded_micro = 9_999_999;
    v.lose_boats(3);
    // 3/10 of the cargo is floored, not rounded.
    assert_eq!((v.convoys, v.lost_convoys, v.lost_micro, v.cargo_micro), (7, 3, 2_999_999, 7_000_000));
    v.lose_boats(100);
    assert_eq!((v.convoys, v.lost_convoys, v.lost_micro, v.cargo_micro), (0, 10, 9_999_999, 0));
    // An empty convoy has nothing left to lose and must not divide by zero.
    v.lose_boats(1);
    assert_eq!((v.convoys, v.lost_convoys, v.lost_micro), (0, 10, 9_999_999));
    assert_eq!(v.cargo_micro + v.lost_micro, v.loaded_micro);
}

#[test]
fn reserved_convoys_count_only_active_voyages_of_the_owner() {
    let mut w = world();
    put(&mut w, voyage(1, &[SEA_A]));
    let mut other_owner = voyage(2, &[SEA_A]);
    other_owner.owner = 1;
    other_owner.convoys = 7;
    put(&mut w, other_owner);
    let mut done = voyage(3, &[SEA_A]);
    done.finished_hour = Some(4);
    done.convoys = 3;
    put(&mut w, done);
    assert_eq!(sea_refuel_reserved_convoys(&w, CountryId(0)), 10);
    assert_eq!(sea_refuel_reserved_convoys(&w, CountryId(1)), 7);
    assert_eq!(aoww_core::sim::sea_refuel::sea_refuel_voyages(&w, CountryId(0)).len(), 2, "finished voyages stay listed");
    assert_eq!(aoww_core::sim::sea_refuel::sea_refuel_voyages(&w, CountryId(1)).len(), 1);
    assert!(sea_refuel_hourly_work(&w));
    w.naval.sea_refuel_runtime.voyages.iter_mut().for_each(|v| v.finished_hour = Some(5));
    assert!(!sea_refuel_hourly_work(&w));
    assert_eq!(sea_refuel_reserved_convoys(&w, CountryId(0)), 0);
}

#[test]
fn convoys_in_zone_follow_the_sea_province_or_the_next_leg_when_leaving_a_port() {
    let mut w = world();
    {
        let st = Arc::make_mut(&mut w.st);
        st.prov_sea_zone[SEA_A as usize] = 1;
        st.prov_sea_zone[SEA_B as usize] = 1;
        st.prov_sea_zone[SEA_C as usize] = 2;
    }
    put(&mut w, voyage(1, &[SEA_A, SEA_B]));
    let mut far = voyage(2, &[SEA_C]);
    far.convoys = 4;
    put(&mut w, far);
    // Docked in port: no zone yet.
    let mut docked = voyage(3, &[PORT, SEA_A]);
    docked.convoys = 100;
    let docked_index = put(&mut w, docked);
    assert_eq!(sea_refuel_convoys_in_zone(&w, CountryId(0), Some(1)), 10);
    assert_eq!(sea_refuel_convoys_in_zone(&w, CountryId(0), Some(2)), 4);
    assert_eq!(sea_refuel_convoys_in_zone(&w, CountryId(0), None), 14);
    assert_eq!(sea_refuel_convoys_in_zone(&w, CountryId(1), None), 0);
    // Having left the port, it counts in the zone of the sea province it is entering.
    w.naval.sea_refuel_runtime.voyages[docked_index].progress_mm = 1;
    assert_eq!(sea_refuel_convoys_in_zone(&w, CountryId(0), Some(1)), 110);
    assert_eq!(sea_refuel_convoys_in_zone(&w, CountryId(0), None), 114);
}

#[test]
fn sinking_shares_the_loss_across_voyages_in_the_zone_by_remaining_pool() {
    let mut w = world();
    {
        let st = Arc::make_mut(&mut w.st);
        st.prov_sea_zone[SEA_A as usize] = 1;
        st.prov_sea_zone[SEA_C as usize] = 2;
    }
    let a = put(&mut w, voyage(1, &[SEA_A]));
    let b = put(&mut w, voyage(2, &[SEA_C]));
    let mut foreign = voyage(3, &[SEA_A]);
    foreign.owner = 1;
    let c = put(&mut w, foreign);
    // Only zone 1 of owner 0 is hit: the whole remaining loss lands on voyage 1.
    let (mut pool, mut remaining) = (10, 4);
    sink_sea_refuel_convoys(&mut w, CountryId(0), Some(1), &mut pool, &mut remaining);
    assert_eq!((pool, remaining), (0, 0));
    assert_eq!((voyage_at(&w, a).convoys, voyage_at(&w, a).lost_convoys, voyage_at(&w, a).cargo_micro), (6, 4, 6 * MICRO));
    assert_eq!(voyage_at(&w, a).lost_micro, 4 * MICRO);
    assert_eq!(voyage_at(&w, b).convoys, 10);
    assert_eq!(voyage_at(&w, c).convoys, 10, "another owner is never hit");
    // Everywhere: the remaining loss is split by each voyage's share of what is left in the pool.
    let (mut pool, mut remaining) = (16, 8);
    sink_sea_refuel_convoys(&mut w, CountryId(0), None, &mut pool, &mut remaining);
    // a holds 6 of 16 -> 3; b then holds 10 of the remaining 10 and takes the other 5.
    assert_eq!(voyage_at(&w, a).convoys, 3);
    assert_eq!(voyage_at(&w, b).convoys, 5);
    assert_eq!((pool, remaining), (0, 0));
    // An empty pool drops nothing.
    let (mut pool, mut remaining) = (0, 5);
    sink_sea_refuel_convoys(&mut w, CountryId(0), None, &mut pool, &mut remaining);
    assert_eq!((voyage_at(&w, a).convoys, voyage_at(&w, b).convoys, remaining), (3, 5, 5));
}

#[test]
fn stock_loss_is_attributed_to_voyages_and_finishes_emptied_ones() {
    let mut w = world();
    let mut a = voyage(1, &[SEA_A]);
    a.convoys = 6;
    a.initial_convoys = 6;
    a.cargo_micro = 6 * MICRO;
    a.loaded_micro = 6 * MICRO;
    a.last_nav_hour = 9;
    let a = put(&mut w, a);
    let mut b = voyage(2, &[SEA_C]);
    b.convoys = 2;
    b.initial_convoys = 2;
    b.cargo_micro = 2 * MICRO;
    b.loaded_micro = 2 * MICRO;
    b.last_nav_hour = 9;
    let b = put(&mut w, b);
    // Nothing is missing yet: the national pool covers the 8 reserved boats.
    w.pools.convoys[0] = 8;
    reconcile_sea_refuel_stock_loss(&mut w, CountryId(0), "no loss");
    assert_eq!((voyage_at(&w, a).convoys, voyage_at(&w, b).convoys), (6, 2));
    assert!(voyage_at(&w, a).reason.is_empty());
    // The pool fell to 4: 4 boats are missing, shared 3 / 1 by remaining pool (6 of 8, then 2 of 2).
    w.pools.convoys[0] = 4;
    reconcile_sea_refuel_stock_loss(&mut w, CountryId(0), "stock removed");
    assert_eq!((voyage_at(&w, a).convoys, voyage_at(&w, a).lost_convoys), (3, 3));
    assert_eq!((voyage_at(&w, b).convoys, voyage_at(&w, b).lost_convoys), (1, 1));
    assert_eq!(voyage_at(&w, a).lost_micro, 3 * MICRO);
    assert_eq!(voyage_at(&w, b).reason, "stock removed");
    assert!(voyage_at(&w, a).finished_hour.is_none());
    // The pool is now empty: every remaining boat is gone and the voyages finish no earlier
    // than their own last navigation hour.
    w.pools.convoys[0] = 0;
    reconcile_sea_refuel_stock_loss(&mut w, CountryId(0), "all gone");
    for i in [a, b] {
        let v = voyage_at(&w, i);
        assert_eq!((v.convoys, v.cargo_micro), (0, 0));
        assert_eq!(v.finished_hour, Some(9), "{i}: military hour 0 is clamped up to the last navigation hour");
        assert_eq!(v.lost_micro, v.loaded_micro);
    }
}

#[test]
fn inheriting_a_country_hands_over_only_its_active_voyages_and_sends_them_home() {
    let mut w = world();
    let a = put(&mut w, voyage(1, &[SEA_A]));
    let mut done = voyage(2, &[SEA_A]);
    done.finished_hour = Some(3);
    done.convoys = 0;
    let done = put(&mut w, done);
    let mut other = voyage(3, &[SEA_A]);
    other.owner = 1;
    let other = put(&mut w, other);
    inherit_sea_refuel_country(&mut w, 0, 1);
    let v = voyage_at(&w, a);
    assert_eq!(v.owner, 1);
    assert!(v.returning && !v.cancelled);
    assert_eq!(v.reason, "supplier assets inherited; cargo returning under new title");
    assert_eq!(v.source_owner, 0, "the original supplier is kept for the record");
    assert_eq!(voyage_at(&w, done).owner, 0);
    assert!(!voyage_at(&w, done).returning);
    assert_eq!(voyage_at(&w, other).owner, 1);
    assert!(!voyage_at(&w, other).returning, "voyages already owned by the heir are untouched");
}

#[test]
fn clearing_a_country_loses_its_active_voyages_and_their_convoys_from_the_pool() {
    let mut w = world();
    w.event_queue.script_military_hour = Some(2);
    let mut a = voyage(1, &[SEA_A]);
    a.last_nav_hour = 5;
    let a = put(&mut w, a);
    let b = put(&mut w, voyage(2, &[SEA_B]));
    let mut other = voyage(3, &[SEA_B]);
    other.owner = 1;
    let other = put(&mut w, other);
    w.pools.convoys[1] = 30;
    // Voyage b already finished and must not be debited a second time.
    w.naval.sea_refuel_runtime.voyages[b].finished_hour = Some(1);
    w.naval.sea_refuel_runtime.voyages[b].convoys = 0;
    clear_sea_refuel_country(&mut w, CountryId(0));
    let v = voyage_at(&w, a);
    assert_eq!((v.convoys, v.lost_convoys, v.cargo_micro, v.lost_micro), (0, 10, 0, 10 * MICRO));
    assert_eq!(v.finished_hour, Some(5), "never earlier than the last navigation hour");
    assert!(v.reason.starts_with("country retired"));
    assert_eq!(w.pools.convoys[0], 40);
    assert_eq!(w.pools.convoys[1], 30);
    assert!(voyage_at(&w, other).finished_hour.is_none());
    assert_eq!(voyage_at(&w, b).finished_hour, Some(1));
}

#[test]
fn clearing_never_drives_the_national_convoy_pool_negative() {
    let mut w = world();
    put(&mut w, voyage(1, &[SEA_A]));
    w.pools.convoys[0] = 4;
    clear_sea_refuel_country(&mut w, CountryId(0));
    assert_eq!(w.pools.convoys[0], 0);
}

#[test]
fn cancel_check_requires_an_owned_active_voyage_and_rejects_other_commands() {
    let mut w = world();
    put(&mut w, voyage(7, &[SEA_A]));
    let mut done = voyage(8, &[SEA_A]);
    done.finished_hour = Some(1);
    put(&mut w, done);
    let check = |w: &World, cmd: SeaRefuelCommand| aoww_core::sim::sea_refuel::sea_refuel_check(w, &Command::SeaRefuel(cmd));
    assert_eq!(check(&w, cancel(0, 7)), Ok(()));
    assert_eq!(check(&w, cancel(1, 7)), Err(aoww_core::sim::CommandError::not_found("owned active fuel voyage not found")));
    assert_eq!(check(&w, cancel(0, 9)), Err(aoww_core::sim::CommandError::not_found("owned active fuel voyage not found")));
    assert_eq!(
        check(&w, cancel(0, 8)),
        Err(aoww_core::sim::CommandError::not_found("owned active fuel voyage not found")),
        "a finished voyage cannot be cancelled"
    );
    assert_eq!(
        aoww_core::sim::sea_refuel::sea_refuel_check(
            &w,
            &Command::Economy(aoww_core::sim::EconomyCommand::Recruit { owner: CountryId(0), template: 0, count: 1 })
        ),
        { Err(aoww_core::sim::CommandError::Invalid("not a sea-refuel command")) }
    );
}

#[test]
fn applying_cancel_turns_the_transport_around_without_refunding() {
    let mut w = world();
    let fuel_before = (w.pools.fuel[0], w.pools.convoys[0]);
    let i = put(&mut w, voyage(7, &[SEA_A]));
    assert!(apply_sea_refuel(&mut w, &cancel(1, 7)).is_err(), "another country cannot cancel it");
    assert!(apply_sea_refuel(&mut w, &cancel(0, 99)).is_err());
    assert!(!voyage_at(&w, i).cancelled);
    apply_sea_refuel(&mut w, &cancel(0, 7)).unwrap();
    let v = voyage_at(&w, i);
    assert!(v.cancelled && v.returning && v.finished_hour.is_none());
    assert_eq!(v.reason, "cancelled; cargo and convoys physically returning");
    assert_eq!((v.convoys, v.cargo_micro), (10, 10 * MICRO));
    assert_eq!((w.pools.fuel[0], w.pools.convoys[0]), fuel_before, "no remote refund");
    // A cancelled voyage is still active until it docks, so it can be cancelled again harmlessly.
    assert!(aoww_core::sim::sea_refuel::sea_refuel_check(&w, &Command::SeaRefuel(cancel(0, 7))).is_ok());
}

#[test]
fn launch_refusals_name_the_missing_physical_precondition() {
    let mut w = world();
    let launch = |owner: u16, fleet: u32| sea_refuel_quote(&w, CountryId(owner), fleet, PORT, 10);
    assert_eq!(launch(0, 1), Err(aoww_core::sim::CommandError::not_found("owned task force not found")));
    w.naval.fleet_registry.fleets.push(fleet(1, 0));
    // A registered task force without named hulls has no physical recipient.
    assert_eq!(
        sea_refuel_quote(&w, CountryId(0), 1, PORT, 10),
        Err(aoww_core::sim::CommandError::Forbidden("sea refuel requires actual named hulls"))
    );
    assert_eq!(
        sea_refuel_quote(&w, CountryId(1), 1, PORT, 10),
        Err(aoww_core::sim::CommandError::not_found("owned task force not found")),
        "the fleet belongs to owner 0"
    );
    w.alive[0] = false;
    assert_eq!(
        sea_refuel_quote(&w, CountryId(0), 1, PORT, 10),
        Err(aoww_core::sim::CommandError::Forbidden("supplier country is not alive"))
    );
    let cmd = SeaRefuelCommand::LaunchSeaRefuel { owner: CountryId(0), fleet: 1, source_port: PORT, fuel: 10, expected: None };
    assert!(apply_sea_refuel(&mut w, &cmd).is_err());
    assert!(w.naval.sea_refuel_runtime.voyages.is_empty(), "a refused launch creates nothing");
}

#[test]
fn panel_reports_unresolved_capacity_and_lists_own_ports_and_voyages() {
    let mut w = world();
    assert_eq!(aoww_core::sim::sea_refuel::sea_refuel_panel(&w, CountryId(0), 1, None, 0).unwrap_err(), "owned task force not found");
    w.naval.fleet_registry.fleets.push(fleet(1, 0));
    w.naval.fleet_registry.fleets.push(fleet(2, 0));
    Arc::make_mut(&mut w.st).naval_bases[62] = 1;
    let mut mine = voyage(1, &[SEA_A]);
    mine.fleet = 1;
    put(&mut w, mine);
    let mut sibling = voyage(2, &[SEA_A]);
    sibling.fleet = 2;
    put(&mut w, sibling);
    let panel = aoww_core::sim::sea_refuel::sea_refuel_panel(&w, CountryId(0), 1, Some(PORT), 25).unwrap();
    assert!(!panel.capacity_resolved);
    assert_eq!((panel.capacity_micro, panel.stored_micro, panel.suggested_fuel), (0, 0, 0));
    assert_eq!(panel.selected_port, Some(PORT));
    assert_eq!(panel.requested_fuel, 25);
    assert_eq!(panel.ports.iter().map(|p| p.province).collect::<Vec<_>>(), vec![PORT, 62]);
    assert!(panel.ports.iter().all(|p| p.controller_tag == "GER"));
    assert!(panel.quote.is_none());
    assert_eq!(panel.refusal.as_deref(), Some("sea refuel requires actual named hulls"), "an explicit port quote surfaces its own refusal");
    assert_eq!(panel.voyages.iter().map(|v| v.id).collect::<Vec<_>>(), vec![1], "only this task force's voyages");
    // Without a chosen port the unresolved-hull refusal is reported instead.
    let unselected = aoww_core::sim::sea_refuel::sea_refuel_panel(&w, CountryId(0), 1, None, 0).unwrap();
    assert!(unselected.refusal.unwrap().contains("fully named live hulls"));
    w.alive[0] = false;
    assert_eq!(aoww_core::sim::sea_refuel::sea_refuel_panel(&w, CountryId(0), 1, None, 0).unwrap_err(), "supplier country is not alive");
}

#[test]
fn navigation_without_a_recipient_returns_to_the_source_port_and_advances_by_speed() {
    let mut w = world();
    let len = edge_mm(&w, SEA_B, SEA_A);
    let mut v = voyage(1, &[SEA_A, SEA_B, SEA_C]);
    v.leg = 1;
    v.speed_mm_hour = len / 2;
    let i = put(&mut w, v);
    // The clock has not moved: nothing happens.
    advance_sea_refuel_navigation(&mut w, 0);
    assert_eq!(voyage_at(&w, i).route.len(), 3);
    assert!(!voyage_at(&w, i).returning);
    // Hour 3 with no recipient: the voyage turns around, replans to the source port from where it
    // is and sails three hours at half an edge per hour.
    advance_sea_refuel_navigation(&mut w, 3);
    let v = voyage_at(&w, i);
    assert!(v.returning);
    assert_eq!(v.reason, "recipient unavailable/docked/changed owner; returning");
    assert_eq!(v.last_nav_hour, 3);
    assert_eq!(v.route, vec![SEA_B, SEA_A, PORT]);
    let first = edge_mm(&w, SEA_B, SEA_A);
    let second = edge_mm(&w, SEA_A, PORT);
    let travelled = len / 2 * 3;
    assert!(travelled >= first && travelled < first + second);
    assert_eq!((v.leg, v.progress_mm), (1, travelled - first));
    // Hour 3 again is not a new hour.
    advance_sea_refuel_navigation(&mut w, 3);
    assert_eq!(voyage_at(&w, i).progress_mm, travelled - first);
}

#[test]
fn navigation_stops_exactly_on_a_node_and_wastes_no_progress_past_the_route_end() {
    let mut w = world();
    let len = edge_mm(&w, SEA_B, SEA_A);
    let mut exact = voyage(1, &[SEA_B]);
    exact.speed_mm_hour = len;
    let exact = put(&mut w, exact);
    // Hour 1: replanned route [B, A, PORT]; one full edge puts it on A with zero progress.
    advance_sea_refuel_navigation(&mut w, 1);
    let v = voyage_at(&w, exact);
    assert_eq!((v.leg, v.progress_mm), (1, 0));
    let mut long = voyage(2, &[SEA_B]);
    long.fleet = 2;
    long.speed_mm_hour = 10 * len;
    let long = put(&mut w, long);
    advance_sea_refuel_navigation(&mut w, 1);
    // Hour 1 is already consumed by voyage 1 (last_nav_hour 1): it must not move again.
    assert_eq!((voyage_at(&w, exact).leg, voyage_at(&w, exact).progress_mm), (1, 0));
    // Voyage 2 had last_nav_hour 0, so it sailed to the end of its route and stopped on the port.
    let v = voyage_at(&w, long);
    assert_eq!(v.route, vec![SEA_B, SEA_A, PORT]);
    assert_eq!((v.leg, v.progress_mm), (2, 0));
    assert!(v.at_end());
}

#[test]
fn navigation_resumes_from_the_progress_already_made_on_the_current_edge() {
    let mut w = world();
    let len = edge_mm(&w, SEA_A, SEA_B);
    let mut v = voyage(1, &[SEA_A, SEA_B, SEA_C]);
    v.progress_mm = len / 2;
    v.speed_mm_hour = len / 2;
    let i = put(&mut w, v);
    advance_sea_refuel_navigation(&mut w, 1);
    // Half an edge was already sailed, so half an edge of work completes it exactly.
    let v = voyage_at(&w, i);
    assert_eq!((v.leg, v.progress_mm), (1, 0));
    assert_eq!(v.route, vec![SEA_A, SEA_B, SEA_C], "mid-edge voyages are not replanned");
}

#[test]
fn navigation_waits_when_no_port_is_left_to_return_to() {
    let mut w = world();
    Arc::make_mut(&mut w.st).naval_bases.fill(0);
    let mut v = voyage(1, &[SEA_A, SEA_B]);
    v.leg = 1;
    let i = put(&mut w, v);
    advance_sea_refuel_navigation(&mut w, 5);
    let v = voyage_at(&w, i);
    assert!(v.returning);
    assert_eq!(v.reason, "no open physical route; cargo/convoys remain reserved");
    assert_eq!((v.route.clone(), v.leg, v.progress_mm), (vec![SEA_A, SEA_B], 1, 0));
    assert!(v.finished_hour.is_none());
    assert_eq!((v.convoys, v.cargo_micro), (10, 10 * MICRO), "nothing is lost while waiting");
}

#[test]
fn navigation_destroys_voyages_of_a_dead_supplier_or_docked_at_a_lost_port() {
    let mut w = world();
    let dead = put(&mut w, voyage(1, &[SEA_A]));
    w.pools.convoys[0] = 50;
    w.alive[0] = false;
    advance_sea_refuel_navigation(&mut w, 4);
    let v = voyage_at(&w, dead);
    assert_eq!(v.finished_hour, Some(4));
    assert_eq!((v.convoys, v.lost_convoys, v.cargo_micro, v.lost_micro), (0, 10, 0, 10 * MICRO));
    assert_eq!(v.reason, "supplier retired or transport captured while physically docked");
    assert_eq!(w.pools.convoys[0], 40, "its boats leave the national pool");
    // A voyage sitting on a land province that is not a usable port is lost too ...
    let mut w = world();
    let docked = put(&mut w, voyage(1, &[62]));
    // ... while one docked at a real port merely turns around.
    let mut at_port = voyage(2, &[PORT]);
    at_port.fleet = 2;
    let at_port = put(&mut w, at_port);
    advance_sea_refuel_navigation(&mut w, 2);
    assert_eq!(voyage_at(&w, docked).finished_hour, Some(2));
    assert_eq!(voyage_at(&w, docked).lost_convoys, 10);
    let v = voyage_at(&w, at_port);
    assert!(v.finished_hour.is_none() && v.returning);
    assert_eq!(v.convoys, 10);
    assert_eq!(w.pools.convoys[0], 40);
}

#[test]
fn settlement_of_an_empty_convoy_writes_off_the_cargo_once_per_hour() {
    let mut w = world();
    let mut v = voyage(1, &[SEA_A]);
    v.convoys = 0;
    v.initial_convoys = 10;
    v.lost_convoys = 10;
    let i = put(&mut w, v);
    settle_sea_refuel_deliveries(&mut w, 5);
    let v = voyage_at(&w, i);
    assert_eq!((v.cargo_micro, v.lost_micro, v.finished_hour, v.last_settle_hour), (0, 10 * MICRO, Some(5), Some(5)));
    // Already finished: a later settlement is a no-op.
    settle_sea_refuel_deliveries(&mut w, 6);
    assert_eq!(voyage_at(&w, i).last_settle_hour, Some(5));
}

#[test]
fn settlement_is_skipped_for_stale_or_already_settled_hours() {
    let mut w = world();
    let mut a = voyage(1, &[SEA_A]);
    a.convoys = 0;
    a.last_nav_hour = 10;
    let a = put(&mut w, a);
    let mut b = voyage(2, &[SEA_A]);
    b.fleet = 2;
    b.convoys = 0;
    b.last_settle_hour = Some(8);
    let b = put(&mut w, b);
    // Hour 8 is before a's navigation clock and not after b's last settlement.
    settle_sea_refuel_deliveries(&mut w, 8);
    assert!(voyage_at(&w, a).finished_hour.is_none());
    assert!(voyage_at(&w, b).finished_hour.is_none());
    settle_sea_refuel_deliveries(&mut w, 9);
    assert!(voyage_at(&w, a).finished_hour.is_none(), "still before a's navigation hour");
    assert_eq!(voyage_at(&w, b).finished_hour, Some(9));
}

#[test]
fn a_returning_transport_unloads_into_the_national_pool_up_to_its_fuel_capacity() {
    let mut w = world();
    w.pools.fuel[0] = 10;
    w.pools.max_fuel[0] = 12;
    let mut v = voyage(1, &[PORT]);
    v.returning = true;
    v.cargo_micro = 5 * MICRO;
    v.loaded_micro = 5 * MICRO;
    let i = put(&mut w, v);
    settle_sea_refuel_deliveries(&mut w, 1);
    let v = voyage_at(&w, i);
    // Only 2 of the 5 fuel fit; the rest stays aboard and the convoy keeps its reservation.
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), (12, 0));
    assert_eq!((v.cargo_micro, v.returned_micro), (3 * MICRO, 2 * MICRO));
    assert_eq!((v.convoys, v.released_convoys, v.finished_hour), (10, 0, None));
    assert_eq!(v.reason, "returned port reached; national fuel capacity full");
    // Room appears: the rest unloads, the convoys are released and the voyage finishes.
    w.pools.max_fuel[0] = 100;
    settle_sea_refuel_deliveries(&mut w, 2);
    let v = voyage_at(&w, i);
    assert_eq!(w.pools.fuel[0], 15);
    assert_eq!((v.cargo_micro, v.returned_micro, v.loaded_micro), (0, 5 * MICRO, 5 * MICRO));
    assert_eq!((v.convoys, v.released_convoys, v.finished_hour), (0, 10, Some(2)));
    assert_eq!(v.reason, "returned to a usable port; convoy reservation released");
}

#[test]
fn unloading_a_fractional_cargo_keeps_the_remainder_in_the_carry() {
    let mut w = world();
    w.pools.fuel[0] = 10;
    let mut v = voyage(1, &[PORT]);
    v.returning = true;
    v.cargo_micro = 300_000;
    v.loaded_micro = 300_000;
    put(&mut w, v);
    settle_sea_refuel_deliveries(&mut w, 1);
    // 10.3 fuel is stored as 11 with 0.7 owed.
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), (11, 700_000));
    assert_eq!(airport_fuel::national_available(w.pools.fuel[0], w.air.fuel_carry[0]), 10_300_000);
}

#[test]
fn a_returning_transport_that_is_not_at_a_port_keeps_its_cargo() {
    let mut w = world();
    let mut at_sea = voyage(1, &[SEA_A]);
    at_sea.returning = true;
    let at_sea = put(&mut w, at_sea);
    // A returning voyage midway along its route has not arrived either.
    let mut midway = voyage(2, &[SEA_A, PORT]);
    midway.fleet = 2;
    midway.returning = true;
    let midway = put(&mut w, midway);
    // Nor has one that is only waiting on a port that is no longer usable.
    let mut lost_port = voyage(3, &[62]);
    lost_port.fleet = 3;
    lost_port.returning = true;
    let lost_port = put(&mut w, lost_port);
    settle_sea_refuel_deliveries(&mut w, 1);
    for i in [at_sea, midway, lost_port] {
        let v = voyage_at(&w, i);
        assert_eq!((v.cargo_micro, v.returned_micro, v.finished_hour), (10 * MICRO, 0, None), "voyage index {i}");
        assert_eq!(v.last_settle_hour, Some(1));
    }
    assert_eq!(w.pools.fuel[0], 0);
}

fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_sea_refuel(w, &mut b);
    b.written().map_err(String::from)
}

fn sound(w: &mut World) {
    let mut v = voyage(1, &[PORT, SEA_A, SEA_B]);
    v.launched_hour = 1;
    v.last_nav_hour = 3;
    v.last_settle_hour = Some(2);
    v.leg = 1;
    v.progress_mm = 5;
    v.convoys = 8;
    v.lost_convoys = 1;
    v.released_convoys = 1;
    v.cargo_micro = 6 * MICRO;
    v.delivered_micro = 2 * MICRO;
    v.lost_micro = MICRO;
    v.returned_micro = MICRO;
    put(w, v);
}

#[test]
fn the_save_section_round_trips_a_sound_ledger() {
    let mut w = world();
    sound(&mut w);
    let bytes = encode(&mut w).unwrap();
    let mut restored = world();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_sea_refuel(&mut restored, &mut b);
    assert!(!b.is_err());
    assert_eq!(restored.naval.sea_refuel_runtime, w.naval.sea_refuel_runtime);
    assert_eq!(restored.naval.sea_refuel_runtime.voyages[0].route, vec![PORT, SEA_A, SEA_B]);
}

#[test]
fn the_save_section_refuses_every_inconsistent_voyage() {
    type Mutation = fn(&mut SeaRefuelRuntime);
    let cases: [(&str, Mutation); 20] = [
        ("no convoys at launch", |r| r.voyages[0].initial_convoys = 0),
        ("convoy conservation", |r| r.voyages[0].lost_convoys += 1),
        ("no cargo at launch", |r| {
            r.voyages[0].loaded_micro = 0;
            r.voyages[0].cargo_micro = 0;
            r.voyages[0].delivered_micro = 0;
            r.voyages[0].lost_micro = 0;
            r.voyages[0].returned_micro = 0;
        }),
        ("cargo conservation", |r| r.voyages[0].cargo_micro += 1),
        ("source port outside the map", |r| r.voyages[0].source_port = 9999),
        ("source port not coastal", |r| r.voyages[0].source_port = 1),
        ("id above next_id", |r| r.next_id = 0),
        ("unknown owner", |r| r.voyages[0].owner = 99),
        ("unknown source owner", |r| r.voyages[0].source_owner = 99),
        ("empty source tag", |r| r.voyages[0].source_tag.clear()),
        ("launched after last navigation", |r| r.voyages[0].launched_hour = 4),
        ("navigation in the future", |r| r.voyages[0].last_nav_hour = 25),
        ("settlement before launch", |r| r.voyages[0].last_settle_hour = Some(0)),
        ("settlement after navigation", |r| r.voyages[0].last_settle_hour = Some(4)),
        ("cancelled but not returning", |r| r.voyages[0].cancelled = true),
        ("route is not navigable", |r| r.voyages[0].route = vec![PORT, 62]),
        ("leg past the route", |r| r.voyages[0].leg = 3),
        ("zero speed", |r| r.voyages[0].speed_mm_hour = 0),
        ("zero range", |r| r.voyages[0].range_m = 0),
        ("finished voyage still holds boats", |r| r.voyages[0].finished_hour = Some(3)),
    ];
    let mut accepted = Vec::new();
    for (name, mutate) in cases {
        let mut w = world();
        sound(&mut w);
        assert!(encode(&mut w).is_ok(), "baseline must be sound before: {name}");
        mutate(&mut w.naval.sea_refuel_runtime);
        if encode(&mut w).is_ok() {
            accepted.push(name);
        }
    }
    assert!(accepted.is_empty(), "accepted invalid ledgers: {accepted:?}");
}

#[test]
fn the_save_section_keeps_progress_strictly_inside_the_current_edge() {
    let mut w = world();
    sound(&mut w);
    let edge = edge_mm(&w, SEA_A, SEA_B);
    w.naval.sea_refuel_runtime.voyages[0].progress_mm = edge - 1;
    assert!(encode(&mut w).is_ok());
    w.naval.sea_refuel_runtime.voyages[0].progress_mm = edge;
    assert!(encode(&mut w).is_err());
}

#[test]
fn the_save_section_allows_no_progress_past_the_route_end() {
    let mut w = world();
    sound(&mut w);
    w.naval.sea_refuel_runtime.voyages[0].leg = 2;
    w.naval.sea_refuel_runtime.voyages[0].progress_mm = 1;
    assert!(encode(&mut w).is_err());
    w.naval.sea_refuel_runtime.voyages[0].progress_mm = 0;
    assert!(encode(&mut w).is_ok());
}

#[test]
fn the_save_section_requires_strictly_increasing_voyage_ids() {
    let mut w = world();
    sound(&mut w);
    let mut second = voyage(1, &[PORT]);
    second.launched_hour = 1;
    second.last_nav_hour = 3;
    second.fleet = 2;
    w.naval.sea_refuel_runtime.voyages.push(second);
    assert!(encode(&mut w).is_err(), "duplicate id");
    w.naval.sea_refuel_runtime.voyages[1].id = 2;
    w.naval.sea_refuel_runtime.next_id = 2;
    assert!(encode(&mut w).is_ok());
    w.naval.sea_refuel_runtime.voyages.swap(0, 1);
    assert!(encode(&mut w).is_err(), "descending ids");
}

#[test]
fn the_save_section_bounds_a_finished_voyage_by_its_own_clock() {
    let mut w = world();
    sound(&mut w);
    {
        let v = &mut w.naval.sea_refuel_runtime.voyages[0];
        v.convoys = 0;
        v.released_convoys = 9;
        v.cargo_micro = 0;
        v.returned_micro = 7 * MICRO;
    }
    // launched at 1, last navigated at 3, "now" is the end of day 0 (hour 24).
    for (hour, ok) in [(0, false), (2, false), (3, true), (24, true), (25, false)] {
        w.naval.sea_refuel_runtime.voyages[0].finished_hour = Some(hour);
        assert_eq!(encode(&mut w).is_ok(), ok, "finished at hour {hour}");
    }
}

#[test]
fn reservations_must_fit_the_pool_and_target_each_task_force_once() {
    let mut w = world();
    assert!(sea_refuel_reservations_valid(&w));
    put(&mut w, voyage(1, &[SEA_A]));
    assert!(sea_refuel_reservations_valid(&w));
    w.pools.convoys[0] = 9;
    assert!(!sea_refuel_reservations_valid(&w), "10 reserved boats exceed a pool of 9");
    w.pools.convoys[0] = 10;
    assert!(sea_refuel_reservations_valid(&w));
    // A finished voyage no longer reserves anything.
    w.pools.convoys[0] = 0;
    w.naval.sea_refuel_runtime.voyages[0].finished_hour = Some(1);
    assert!(sea_refuel_reservations_valid(&w));
    // Two active voyages to the same task force are never legal.
    w.pools.convoys[0] = 50;
    w.naval.sea_refuel_runtime.voyages[0].finished_hour = None;
    let mut twin = voyage(2, &[SEA_B]);
    twin.fleet = 1;
    put(&mut w, twin);
    assert!(!sea_refuel_reservations_valid(&w));
    w.naval.sea_refuel_runtime.voyages[1].owner = 1;
    w.pools.convoys[1] = 10;
    assert!(sea_refuel_reservations_valid(&w), "the same fleet id under another owner is a different target");
}
