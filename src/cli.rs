//! `aoww cli`: a line shell over the player JSON protocol (`docs/player.md#cli-windows`).
//! Every game action goes through the same `player::Runtime` validation and receipts as
//! `aoww player`; this file only turns words into JSON and prints the JSON answers.
use crate::assets::loc::Loc;
use crate::player::{Action, ActionRequest, Query, Runtime};
use crate::replay::{Input, Outcome, Recorder, SegmentStart};
use crate::sim::World;
use serde_json::{Map, Value, json};
use std::io::{BufRead, Write};
mod args;

pub struct Cli {
    pub world: World,
    pub player: u16,
    runtime: Runtime,
    loc: Loc,
    /// Distinguishes refused requests, which do not advance the player revision.
    sent: u64,
    /// `auto-events on`: `step` answers waiting events with their first available option.
    auto_events: bool,
    /// Conferences already announced by `step`.
    reported_peace: Vec<u16>,
    /// `--record`: the recording and the world its snapshots load onto.
    recording: Option<(Recorder, World)>,
}

/// The shell state that an action or a `step` reads and changes. A replayed `step`
/// builds one from its recorded input, so the shell and the replay share this code.
pub(crate) struct Driver<'a> {
    pub world: &'a mut World,
    pub runtime: &'a mut Runtime,
    pub player: u16,
    pub sent: &'a mut u64,
    pub auto_events: bool,
    pub reported_peace: &'a mut Vec<u16>,
}

/// The read-eval-print loop; `script` reads commands from a file instead of the terminal.
pub fn run(mut cli: Cli, pool: &rayon::ThreadPool, script: Option<&std::path::Path>) -> Result<(), String> {
    let interactive = script.is_none() && std::io::IsTerminal::is_terminal(&std::io::stdin());
    let input: Box<dyn BufRead> = match script {
        Some(path) => Box::new(std::io::BufReader::new(std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?)),
        None => Box::new(std::io::BufReader::new(std::io::stdin())),
    };
    println!("{}", pool.install(|| cli.exec("observe"))?);
    println!("type `help` for the commands");
    let prompt = || {
        print!("> ");
        let _ = std::io::stdout().flush();
    };
    if interactive {
        prompt();
    }
    for (index, line) in input.lines().enumerate() {
        let source = || script.map_or("stdin".into(), |p| p.display().to_string());
        let line = line.map_err(|e| format!("{}:{}: {e}", source(), index + 1))?;
        let line = line.trim();
        if matches!(line, "quit" | "exit") {
            break;
        }
        if !line.is_empty() && !line.starts_with('#') {
            if !interactive {
                println!("> {line}");
            }
            match pool.install(|| cli.exec(line)) {
                Ok(text) => println!("{text}"),
                Err(e) if !interactive => return Err(format!("{}:{}: {e}", source(), index + 1)),
                Err(e) => println!("error: {e}"),
            }
        }
        if interactive {
            prompt();
        }
    }
    Ok(())
}

/// `FIELD=VALUE` words as a JSON object. A value is read as JSON when it parses
/// (numbers, booleans, null, lists, objects) and as a string otherwise.
fn fields(words: &[String]) -> Result<Map<String, Value>, String> {
    words
        .iter()
        .map(|word| {
            let (key, value) = word.split_once('=').ok_or_else(|| format!("expected FIELD=VALUE, not `{word}`"))?;
            Ok((key.to_owned(), serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.to_owned()))))
        })
        .collect()
}

impl Cli {
    pub fn new(world: World, player: u16, lang: &str, game_dir: &std::path::Path) -> Result<Cli, String> {
        let mut world = world;
        aoww_core::sim::world_day::set_peace_conference(&mut world, true);
        let runtime = Runtime::from_world(&world);
        let loc = Loc::load(game_dir, lang);
        let mut cli = Cli { world, player, runtime, loc, sent: 0, auto_events: false, reported_peace: Vec::new(), recording: None };
        cli.take_control(player)?;
        Ok(cli)
    }

    fn take_control(&mut self, c: u16) -> Result<(), String> {
        crate::runner::reassert_player_control(&mut self.world, c)?;
        self.player = c;
        self.runtime.loaded(&mut self.world);
        Ok(())
    }

    /// Starts `--record`. Its first segment replaces the world with the reloaded snapshot.
    pub fn record(&mut self, mut recorder: Recorder, base: World) -> Result<(), String> {
        recorder.begin(&mut self.world, &base, &self.runtime, SegmentStart::Session)?;
        self.recording = Some((recorder, base));
        Ok(())
    }

    /// Appends an input already applied; a write failure stops the recording, not the shell.
    fn record_step(&mut self, queued: usize, input: impl FnOnce() -> Input, outcome: Outcome) {
        let Some((recorder, _)) = self.recording.as_mut() else { return };
        if let Err(error) = recorder.step(queued, input(), outcome, &self.world, &self.runtime) {
            eprintln!("命令流記錄已停止：{error}");
            self.recording = None;
        }
    }

    fn driver(&mut self) -> Driver<'_> {
        Driver {
            world: &mut self.world,
            runtime: &mut self.runtime,
            player: self.player,
            sent: &mut self.sent,
            auto_events: self.auto_events,
            reported_peace: &mut self.reported_peace,
        }
    }

    pub fn exec(&mut self, line: &str) -> Result<String, String> {
        if line.trim_start().starts_with('{') {
            let action: Action = serde_json::from_str(line).map_err(|e| e.to_string())?;
            return self.act(action).map(|v| v.to_string());
        }
        let words = args::words(line)?;
        let Some((verb, rest)) = words.split_first() else { return Ok(String::new()) };
        let one = |what: &str| match rest {
            [value] => Ok(value.as_str()),
            _ => Err(format!("`{verb}` takes {what}")),
        };
        Ok(match verb.as_str() {
            "help" | "?" => help(),
            "observe" | "status" => crate::player::observe(&self.world, self.player, self.runtime.revision, Some(&self.loc))?.to_string(),
            "query" => {
                let (topic, rest) = rest.split_first().ok_or("query TOPIC [FIELD=VALUE]...")?;
                let mut q = fields(rest)?;
                q.insert("topic".into(), json!(topic));
                let q: Query = serde_json::from_value(Value::Object(q)).map_err(|e| e.to_string())?;
                crate::player::query(&self.world, self.player, self.runtime.revision, &q, Some(&self.loc))?.to_string()
            }
            "step" => {
                let days = rest.first().map_or(Ok(1), |s| s.parse::<u32>().map_err(|_| format!("bad day count {s}")))?;
                self.step(days)?.to_string()
            }
            "auto-events" => {
                self.auto_events = match one("on|off")? {
                    "on" => true,
                    "off" => false,
                    other => return Err(format!("auto-events on|off, not {other}")),
                };
                json!({"auto_events":self.auto_events}).to_string()
            }
            "player" => {
                let tag = one("a country TAG")?.to_ascii_uppercase();
                let c = self.world.st.tags.iter().position(|t| *t == tag).ok_or_else(|| format!("unknown country tag {tag}"))?;
                let country = aoww_types::cast::to_u16(c);
                let queued = self.world.event_queue.events.len();
                let result = self.take_control(country);
                self.record_step(queued, || Input::CliPlayer { country }, Outcome::Accepted(result.is_ok()));
                result?;
                json!({"player":tag}).to_string()
            }
            "save" => {
                let path = one("a FILE")?;
                aoww_core::sim::save_state::save_to(&self.world, std::path::Path::new(path))?;
                json!({"saved":path,"day":self.world.day}).to_string()
            }
            "load" => {
                let path = one("a FILE")?;
                let mut loaded = self.world.clone();
                aoww_core::sim::save_state::load_from(&mut loaded, std::path::Path::new(path))?;
                crate::runner::reassert_player_control(&mut loaded, self.player)?;
                self.world = loaded;
                self.reported_peace.clear();
                self.runtime.loaded(&mut self.world);
                if let Some((recorder, base)) = self.recording.as_mut()
                    && let Err(error) = recorder.begin(&mut self.world, base, &self.runtime, SegmentStart::Load(path.into()))
                {
                    eprintln!("命令流記錄已停止：{error}");
                    self.recording = None;
                }
                json!({"loaded":path,"day":self.world.day}).to_string()
            }
            kind => {
                let mut action = fields(rest)?;
                action.insert("kind".into(), json!(kind.replace('-', "_")));
                let action: Action = serde_json::from_value(Value::Object(action)).map_err(|e| e.to_string())?;
                self.act(action)?.to_string()
            }
        })
    }

    /// One action through the player protocol, with a fresh command ID.
    fn act(&mut self, action: Action) -> Result<Value, String> {
        let request = self.driver().request(action);
        let (queued, owner) = (self.world.event_queue.events.len(), self.player);
        let result = self.runtime.execute_with_advance_policy(&mut self.world, owner, &request, &|_, _| false);
        let input = || Input::Player { owner, request: crate::replay::player_request_text(&request), popup_pause: false };
        self.record_step(queued, input, Outcome::Accepted(result.is_ok()));
        result
    }

    /// `step`, recorded with the shell state it reads.
    fn step(&mut self, days: u32) -> Result<Value, String> {
        let (queued, owner, sent, auto_events) = (self.world.event_queue.events.len(), self.player, self.sent, self.auto_events);
        let reported_peace = self.reported_peace.clone();
        let result = self.driver().step(days);
        let outcome = Outcome::Reply(result.as_ref().map(Value::to_string).map_err(Clone::clone));
        self.record_step(queued, || Input::CliStep { owner, days, auto_events, reported_peace, sent }, outcome);
        result
    }
}

impl Driver<'_> {
    fn request(&mut self, action: Action) -> ActionRequest {
        *self.sent += 1;
        let command_id = format!("cli-{}-{}", self.runtime.revision, self.sent);
        ActionRequest { command_id, player_revision: self.runtime.revision, action }
    }

    fn act(&mut self, action: Action) -> Result<Value, String> {
        let request = self.request(action);
        self.runtime.execute_with_advance_policy(self.world, self.player, &request, &|_, _| false)
    }

    /// Advances up to `days`, stopping at an unanswered event or a newly collapsed enemy.
    /// The whole span, including events answered by `auto-events`, is one transaction.
    pub fn step(&mut self, days: u32) -> Result<Value, String> {
        let (world, revision, reported) = (self.world.clone(), self.runtime.revision, self.reported_peace.clone());
        self.step_segments(days).inspect_err(|_| {
            (*self.world, self.runtime.revision, *self.reported_peace) = (world, revision, reported);
        })
    }

    fn step_segments(&mut self, days: u32) -> Result<Value, String> {
        let me = self.player;
        let mut answered = Vec::new();
        let mut advanced = 0;
        let mut stop_reason = "completed";
        while advanced < days {
            if self.auto_events && self.answer_first_event(&mut answered)? {
                continue;
            }
            let reported = &self.reported_peace;
            let collapsed = |w: &World, me: u16| w.war.peace_pending.iter().any(|p| p.winner == me && !reported.contains(&p.defeated));
            let progress = crate::player::advance_days_atomically(self.world, Some(me), days - advanced, &collapsed)?;
            if progress.advanced > 0 {
                drop(std::mem::take(&mut self.world.event_queue.events)); // The line shell reports no event feed.
                self.runtime.changed(self.world);
            }
            advanced += progress.advanced;
            stop_reason = progress.stop_reason;
            match stop_reason {
                "event" if self.auto_events && progress.advanced > 0 => {}
                "notification" => {
                    let fresh = self.world.war.peace_pending.iter().filter(|p| p.winner == me).map(|p| p.defeated);
                    let fresh: Vec<u16> = fresh.filter(|d| !self.reported_peace.contains(d)).collect();
                    self.reported_peace.extend(fresh);
                    break;
                }
                _ => break,
            }
        }
        let (y, m, d) = aoww_core::sim::world_day::date(self.world);
        Ok(json!({"advanced":advanced,"day":self.world.day,"date":format!("{y}.{m:02}.{d:02}"),
            "stop_reason":stop_reason,"auto_answered":answered}))
    }

    /// Answers the waiting country or operative event with its first enabled option.
    fn answer_first_event(&mut self, answered: &mut Vec<Value>) -> Result<bool, String> {
        let me = self.player;
        let observed = crate::player::observe(self.world, me, self.runtime.revision, None)?;
        let event = observed.get("event");
        let action = if let (Some(id), Some(option)) = (
            event.and_then(|e| e.get("id")).and_then(|v| v.as_str()),
            event.and_then(|e| e.get("options")).and_then(|o| o.get(0)).and_then(|o| o.get("option")).and_then(|v| v.as_u64()),
        ) {
            Action::EventChoose { event: id.into(), option: aoww_types::cast::to_u16(option) }
        } else if let Some(event) = crate::query::operative_events::player_operative_event(&crate::query::RULES, self.world, me) {
            let Some(choice) = event.choices.first() else { return Ok(false) };
            Action::OperativeEventChoice { dispatch_id: event.dispatch_id, option: choice.index }
        } else {
            return Ok(false);
        };
        answered.push(serde_json::to_value(&action).map_err(|e| e.to_string())?);
        self.act(action)?;
        Ok(true)
    }
}

/// The syntax plus the action kinds and query topics the protocol itself reports.
fn help() -> String {
    let kinds = serde_json::from_value::<Action>(json!({"kind":"?"})).err().map(|e| e.to_string()).unwrap_or_default();
    let topics = crate::player::query_topics();
    format!(
        "\
Each line is one of:
  observe                          this country's summary (JSON)
  query TOPIC [FIELD=VALUE]...     e.g. query research search=artillery available_only=true limit=10
  KIND [FIELD=VALUE]...            an action, e.g. research_start slot=0 technology=interwar_artillery
  {{\"kind\":...}}                   the same action as one JSON object
  step [DAYS] | auto-events on|off | player TAG | save FILE | load FILE | help | quit
VALUE is read as JSON when it parses (1, true, null, [1,2], {{...}}) and as text otherwise; quote
values with spaces. `-` in KIND reads as `_`. Field names are those of docs/player.md.
Action kinds: {}
Query topics: {topics}",
        kinds.split_once("expected one of ").map_or(kinds.as_str(), |(_, list)| list)
    )
}

#[cfg(test)]
mod tests;
