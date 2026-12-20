use super::*;

fn actor(id: u64, slot: Option<u8>) -> OperativeActorRecord {
    OperativeActorRecord { id: OperativeActorId(id), slot, ..Default::default() }
}

fn check(state: &OperativeEventState) -> bool {
    state.is_valid(4, 10, |_| true, |_| true, |_| true, |_| true)
}

#[test]
fn default_state_is_valid_and_zero_counters_are_not() {
    assert!(check(&OperativeEventState::default()));
    let state = OperativeEventState { next_choice_id: 0, ..Default::default() };
    assert!(!check(&state));
}

#[test]
fn actor_ids_must_be_unique_and_below_the_counter() {
    let mut state = OperativeEventState { next_actor_id: 3, actors: vec![actor(1, Some(0)), actor(2, Some(1))], ..Default::default() };
    assert!(check(&state));
    state.actors[1].id = OperativeActorId(1);
    assert!(!check(&state));
    state.actors[1].id = OperativeActorId(3);
    assert!(!check(&state));
    state.actors[1] = actor(2, Some(0));
    assert!(!check(&state), "two actors share one slot");
}

#[test]
fn envelopes_need_known_actor_and_fresh_choice() {
    let mut state = OperativeEventState { next_actor_id: 2, next_choice_id: 2, actors: vec![actor(1, None)], ..Default::default() };
    let envelope = OperativeEventEnvelope {
        choice_id: 1,
        frame: OperativeHookFrame { actor: Some(OperativeActorId(1)), dispatch_id: 1, ..Default::default() },
        snapshot: actor(1, None),
        ..Default::default()
    };
    state.next_dispatch_id = 2;
    state.pending.push(envelope.clone());
    assert!(check(&state));
    assert!(!state.is_valid(4, 10, |_| true, |_| true, |_| true, |_| false));
    state.player_events.push(envelope);
    assert!(!check(&state), "duplicate choice id");
}
