//! Previous scheduler expression: test-only oracle for real scheduler observations.
use aoww_core::script::test_runtime::next_script_event_deadline;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::army_abilities::next_army_ability_change;
use aoww_core::sim::operative_events::next_operative_event_deadline;
use aoww_core::sim::test_runtime::next_leader_role_expiry;
use aoww_core::sim::test_runtime::next_timed_unit_leader_trait_expiry;
use aoww_core::sim::volunteers::next_volunteer_deadline;
use aoww_core::testkit::scenarios::next_missile_arrival;

pub(super) fn old_next(w: &World, clock: u64, end: u64, hourly_work: bool) -> u64 {
    let nuke = w.strategic.nuclear_strikes.iter().map(|s| s.due_hour).filter(|&h| h > clock).min().unwrap_or(end);
    nuke.min(aoww_core::sim::raids::execution::next_raid_arrival(w, clock).unwrap_or(end))
        .min(end)
        .min(next_missile_arrival(w, clock).unwrap_or(end))
        .min(next_army_ability_change(w, clock).unwrap_or(end))
        .min(next_operative_event_deadline(w, clock).unwrap_or(end))
        .min(next_script_event_deadline(w, clock).unwrap_or(end))
        .min(next_volunteer_deadline(w, clock).unwrap_or(end))
        .min(next_leader_role_expiry(w, clock).unwrap_or(end))
        .min(next_timed_unit_leader_trait_expiry(w, clock).unwrap_or(end))
        .min(
            w.army_command
                .army_hq_deployments
                .iter()
                .flat_map(|r| [Some(r.ready_hour), r.withdraw_hour])
                .flatten()
                .filter(|&h| h > clock)
                .min()
                .unwrap_or(end),
        )
        .min(if hourly_work { clock + 1 } else { end })
}

#[test]
fn deadline_shortcut_old_oracle_handles_empty_multiple_and_changed_script_deadlines() {
    let (mut w, _, _, _, _) = aoww_core::testkit::deck::fixture();
    w.strategic.nuclear_strikes.clear();
    w.war.conflicts.active_raids.clear();
    w.strategic.missile_strikes.clear();
    w.army_command.army_ability_activations.clear();
    w.intel.operative_event_state.pending.clear();
    w.intel.operative_event_state.actors.clear();
    w.intel.operative_event_state.slot_locks.clear();
    w.event_queue.pending_hourly_events.clear();
    w.army_command.volunteer_deployments.clear();
    w.people.leader_role_expiries.clear();
    w.people.timed_unit_leader_traits.clear();
    w.naval.navy_role_grant_timers.clear();
    w.army_command.army_hq_deployments.clear();
    assert_eq!(old_next(&w, 24, 48, false), 48);
    assert_eq!(old_next(&w, 24, 25, true), 25);
    w.event_queue.pending_hourly_events.extend([(24, 0, 0, 0), (27, 0, 0, 0), (29, 0, 0, 0)]);
    assert_eq!(old_next(&w, 24, 48, false), 27);
    assert_eq!(old_next(&w, 24, 48, true), 25);
    w.event_queue.pending_hourly_events.remove(1);
    assert_eq!(old_next(&w, 24, 48, false), 29);
    w.event_queue.pending_hourly_events.insert(1, (25, 0, 0, 0));
    assert_eq!(old_next(&w, 24, 48, false), 25);
}

thread_local! {
    static DECISIONS: std::cell::RefCell<Option<Vec<(bool, u64, u64)>>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn observe(hourly: bool, clock: u64, next: u64) {
    DECISIONS.with(|rows| {
        if let Some(rows) = rows.borrow_mut().as_mut() {
            rows.push((hourly, clock, next));
        }
    });
}

fn decisions(w: &mut World) -> Vec<(bool, u64, u64)> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            DECISIONS.with(|rows| {
                rows.borrow_mut().take();
            });
        }
    }
    DECISIONS.with(|rows| {
        assert!(rows.borrow_mut().replace(Vec::new()).is_none());
    });
    let _reset = Reset;
    super::observe_hours(w);
    DECISIONS.with(|rows| rows.borrow_mut().take().unwrap())
}

#[test]
fn deadline_shortcut_actual_hourly_and_batched_world_decisions_match_old_oracle() {
    let (mut idle, _) = aoww_core::testkit::world(WarMode::None);
    idle.divisions.clear();
    idle.air.wings.clear();
    idle.naval.fleet_registry.fleets.clear();
    let idle_rows = decisions(&mut idle);
    assert!(
        idle_rows.iter().any(|&(hourly, clock, next)| !hourly && next > clock + 1),
        "idle fixture must execute the future-deadline path: {idle_rows:?}"
    );

    let (mut active, _, _, _, _) = aoww_core::testkit::deck::fixture();
    let active_rows = decisions(&mut active);
    assert!(
        active_rows.iter().any(|&(hourly, clock, next)| hourly && next == clock + 1),
        "active fixture must execute the hourly shortcut: {active_rows:?}"
    );
}
