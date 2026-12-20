use super::*;

pub struct AdvanceProgress {
    pub advanced: u32,
    pub stop_reason: &'static str,
    pub last_day: crate::sim::PhaseTimes,
}
pub fn advance_stop_reason(w: &World, owner: Option<u16>, notification: &dyn Fn(&World, u16) -> bool) -> Option<&'static str> {
    let owner = owner.filter(|&owner| (owner as usize) < w.st.n_countries)?;
    if w.event_queue.player_events.get(usize::from(owner)).is_some_and(|e| !e.is_empty())
        || crate::query::operative_events::has_pending(w, owner)
    {
        Some("event")
    } else if notification(w, owner) {
        Some("notification")
    } else {
        None
    }
}
/// Shared serial daily advance, atomic for the complete requested span.
/// Runtime callbacks do not enter World or command fingerprints/receipts.
pub fn advance_days_atomically(
    w: &mut World,
    owner: Option<u16>,
    days: u32,
    notification: &dyn Fn(&World, u16) -> bool,
) -> Result<AdvanceProgress, String> {
    let mut staged = w.clone();
    let progress = advance_in_place(&mut staged, owner, days, notification)?;
    *w = staged;
    Ok(progress)
}

/// The caller owns the transaction. A failed day can leave partial writes.
fn advance_in_place(
    w: &mut World,
    owner: Option<u16>,
    days: u32,
    notification: &dyn Fn(&World, u16) -> bool,
) -> Result<AdvanceProgress, String> {
    let before = w.day;
    let mut last_day = crate::sim::PhaseTimes::default();
    for _ in 0..days {
        if advance_stop_reason(w, owner, notification).is_some() {
            break;
        }
        last_day = aoww_core::sim::world_day::try_step_day_in_transaction(w)?;
        if advance_stop_reason(w, owner, notification).is_some() {
            break;
        }
    }
    let stop_reason = advance_stop_reason(w, owner, notification).unwrap_or("completed");
    let advanced = w.day - before;
    Ok(AdvanceProgress { advanced, stop_reason, last_day })
}

fn completion<T: Default + PartialEq>(done: T, requested: T) -> &'static str {
    if done == T::default() {
        "unchanged"
    } else if done == requested {
        "committed"
    } else {
        "partial"
    }
}

#[derive(Default)]
pub struct Runtime {
    pub revision: u64,
    pub(super) cache: BTreeMap<String, (String, Result<Value, String>)>,
}
impl Runtime {
    /// Only the runner has an immutable checkpoint equal to its private world.
    /// A skipped publication leaves no matching checkpoint, so stage that day.
    pub(crate) fn advance_timed_day(
        w: &mut World,
        owner: Option<u16>,
        notification: &dyn Fn(&World, u16) -> bool,
        restore: Option<impl FnOnce() -> World>,
    ) -> Result<AdvanceProgress, String> {
        let Some(restore) = restore else {
            return advance_days_atomically(w, owner, 1, notification);
        };
        let result = advance_in_place(w, owner, 1, notification);
        if result.is_err() {
            *w = restore();
        }
        result
    }

    pub fn from_world(w: &World) -> Self {
        Self { revision: w.session.player_command_journal.revision, ..Self::default() }
    }
    /// Loading selects the saved command namespace, while invalidating outstanding revisions.
    pub fn loaded(&mut self, w: &mut World) {
        let previous = self.revision;
        *self = Self::from_world(w);
        self.revision = self.revision.max(previous);
        self.changed(w);
    }
    pub fn changed(&mut self, w: &mut World) {
        self.revision = self.revision.max(w.session.player_command_journal.revision).saturating_add(1).min(u64::MAX - 1);
        w.session.player_command_journal.set_revision(self.revision);
    }
    pub fn check(&self, revision: u64) -> Result<(), String> {
        if revision != self.revision { Err("stale player revision; query or observe again".into()) } else { Ok(()) }
    }
    #[cfg(test)]
    pub fn execute(&mut self, w: &mut World, owner: u16, request: &ActionRequest) -> Result<Value, String> {
        self.execute_with_advance_policy(w, owner, request, &|_, _| false)
    }
    pub fn execute_with_advance_policy(
        &mut self,
        w: &mut World,
        owner: u16,
        request: &ActionRequest,
        notification: &dyn Fn(&World, u16) -> bool,
    ) -> Result<Value, String> {
        if request.command_id.is_empty()
            || request.command_id.len() > 128
            || !request.command_id.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
        {
            return Err("invalid command_id".into());
        }
        let fingerprint = serde_json::to_string(&(owner, request)).map_err(|e| e.to_string())?;
        if let Some(receipt) = w.session.player_command_journal.receipt(&request.command_id) {
            if receipt.fingerprint != fingerprint {
                return Err("command_id reused with different arguments".into());
            }
            return serde_json::from_str(&receipt.response).map_err(|e| format!("invalid saved command receipt: {e}"));
        }
        self.revision = self.revision.max(w.session.player_command_journal.revision);
        if request.player_revision < w.session.player_command_journal.replay_floor {
            return Err("command receipt expired; stale player revision; query or observe before a new command".into());
        }
        if let Some((old, result)) = self.cache.get(&request.command_id) {
            if old != &fingerprint {
                return Err("command_id reused with different arguments".into());
            }
            return result.clone();
        }
        let result = self.execute_new(w, owner, request, notification);
        if let Ok(value) = &result {
            let recorded = w.session.player_command_journal.record(crate::sim::PlayerCommandReceipt {
                revision: self.revision,
                id: request.command_id.clone(),
                fingerprint: fingerprint.clone(),
                response: value.to_string(),
            });
            // The command ID and revision were checked before execution, so recording cannot fail.
            debug_assert!(recorded.is_ok(), "new command ID and increasing revision checked before execution");
        } else {
            // Failed requests never enter the saved journal. Bound this temporary
            // cache independently so invalid traffic cannot exhaust command capacity.
            if self.cache.len() >= crate::sim::PLAYER_COMMAND_LIMIT {
                self.cache.pop_first();
            }
            self.cache.insert(request.command_id.clone(), (fingerprint, result.clone()));
        }
        result
    }
    fn execute_new(
        &mut self,
        w: &mut World,
        owner: u16,
        request: &ActionRequest,
        notification: &dyn Fn(&World, u16) -> bool,
    ) -> Result<Value, String> {
        self.check(request.player_revision)?;
        if self.revision >= u64::MAX - 1 {
            return Err("player revision exhausted".into());
        }
        country(w, owner)?;
        if !w.alive.get(usize::from(owner)).copied().unwrap_or(false) {
            return Err("player country is no longer alive".into());
        }
        if w.session.human_country != Some(owner) {
            return Err("this is not the active human country".into());
        }
        let before = w.day;
        let mut advance_stop_reason = None;
        // Acknowledging an ID consumes a revision even if the simulation stopped before day one.
        let mut outcome = "committed";
        if let Some(command) = plan(w, owner, &request.action)? {
            if let Action::DivisionsMove { divisions, .. } | Action::DivisionsFront { divisions, .. } = &request.action {
                let eligible = divisions.iter().filter(|&&id| aoww_core::sim::world_commands::division_accepts_order(w, id)).count();
                outcome = completion(eligible, divisions.len());
            }
            aoww_core::sim::world_commands::try_apply_command(w, &command)?;
        } else if let Action::Advance { days } = request.action {
            // A refused multi-day request must leave the live world unchanged,
            // even when a later day's live inputs become unresolved.
            let progress = advance_days_atomically(w, Some(owner), days, notification)?;
            outcome = completion(progress.advanced, days);
            advance_stop_reason = Some(progress.stop_reason);
        }
        self.changed(w);
        let action = serde_json::to_value(&request.action).map_err(|e| e.to_string())?;
        Ok(json!({"accepted":true,"outcome":outcome,"command_id":request.command_id,"action":action,"player_revision":self.revision,
            "advanced":w.day-before,"stop_reason":advance_stop_reason,"blocked_on_event":w.event_queue.player_events.get(usize::from(owner)).is_some_and(|e| !e.is_empty()) || crate::query::operative_events::has_pending(w,owner),
            "day":w.day,"message":serde_json::to_string(&request.action).map_err(|e|e.to_string())?}))
    }
}

/// A native, display-free protocol using the same ordered simulation runner as GUI.
pub fn run(sim: crate::runner::SimRunner, owner: u16, loc: Loc) -> Result<(), String> {
    use crate::automation::{Input, Transport};
    use std::time::{Duration, Instant};
    sim.player.store(owner as u32, std::sync::atomic::Ordering::Relaxed);
    sim.command(Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) }));
    sim.command(Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(owner) }));
    let transport = Transport::start();
    while let Ok(input) = transport.rx.recv() {
        let request = match input {
            Input::Eof => break,
            Input::Invalid(error) => {
                Transport::reply(None, Err(error))?;
                continue;
            }
            Input::Request(request) => request,
        };
        let result = (|| -> Result<Value, String> {
            let p = &request.params;
            let receiver = match request.method.as_str() {
                "player.command" => {
                    let command: ActionRequest = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
                    Some(sim.player_action(owner, command).1)
                }
                "player.save" | "player.load" => {
                    let file: FileRequest = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
                    Some(sim.player_file(owner, file, request.method == "player.load").1)
                }
                "player.query" => None,
                "player.observe" | "app.quit" => {
                    if p.as_object().is_none_or(|o| !o.is_empty()) {
                        return Err("this method takes an empty params object".into());
                    }
                    None
                }
                _ => {
                    return Err(
                        "unknown player method; use player.observe, player.query, player.command, player.save, player.load or app.quit"
                            .into(),
                    );
                }
            };
            let receipt = receiver
                .map(|r| r.recv_timeout(Duration::from_secs(60)).map_err(|e| format!("player operation outcome unknown: {e}"))?)
                .transpose()?;
            let ticket = sim.barrier();
            let start = Instant::now();
            loop {
                let published = sim.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if published.completed_ticket >= ticket {
                    let world = std::sync::Arc::clone(&published.world);
                    let revision = published.player_revision;
                    drop(published);
                    let state = observe(&world, owner, revision, Some(&loc))?;
                    return match request.method.as_str() {
                        "player.query" => {
                            let q: Query = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
                            Ok(json!({"query":query(&world,owner,revision,&q,Some(&loc))?,"observation":state}))
                        }
                        "player.command" | "player.save" | "player.load" => Ok(json!({"receipt":receipt,"observation":state})),
                        _ => Ok(state),
                    };
                }
                drop(published);
                if start.elapsed() > Duration::from_secs(60) {
                    return Err("simulation acknowledgement timed out; outcome unknown".into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        })();
        let unknown = result.as_ref().err().is_some_and(|e| e.contains("outcome unknown"));
        Transport::reply(Some(request.id), result)?;
        if request.method == "app.quit" || unknown {
            break;
        }
    }
    Ok(())
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRequest {
    pub player_revision: u64,
    pub path: std::path::PathBuf,
}
