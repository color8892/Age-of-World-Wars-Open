//! Opt-in, local JSON-lines desktop test transport. No listener or World writes.
use serde::Deserialize;
#[cfg(any(feature = "gui", test))]
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};

static PROTOCOL: AtomicBool = AtomicBool::new(false);
pub fn enable() {
    PROTOCOL.store(true, Ordering::Relaxed);
    aoww_core::set_status_to_stderr(true);
}
pub fn enabled() -> bool {
    PROTOCOL.load(Ordering::Relaxed)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

pub enum Input {
    Request(Request),
    Invalid(String),
    Eof,
}
pub struct Transport {
    pub rx: mpsc::Receiver<Input>,
}
impl Transport {
    pub fn start() -> Self {
        // A bounded queue applies backpressure to pipelined clients.
        let (tx, rx) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            let mut reader = stdin.lock();
            loop {
                let mut line = Vec::new();
                match reader.by_ref().take(65_537).read_until(b'\n', &mut line) {
                    Ok(0) => {
                        let _ = tx.send(Input::Eof);
                        break;
                    }
                    Ok(_) if line.len() > 65_536 => {
                        let _ = tx.send(Input::Invalid("request exceeds 64 KiB; connection closed".into()));
                        let _ = tx.send(Input::Eof);
                        break;
                    }
                    Ok(_) => {
                        let input = match serde_json::from_slice::<Request>(&line) {
                            Ok(r) => Input::Request(r),
                            Err(e) => Input::Invalid(e.to_string()),
                        };
                        if tx.send(input).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Input::Invalid(e.to_string()));
                        let _ = tx.send(Input::Eof);
                        break;
                    }
                }
            }
        });
        Self { rx }
    }
    pub fn reply(id: Option<u64>, result: Result<Value, String>) -> Result<(), String> {
        let value = match result {
            Ok(value) => json!({"protocol":1,"id":id,"ok":true,"result":value}),
            Err(error) => json!({"protocol":1,"id":id,"ok":false,"error":error}),
        };
        let mut out = std::io::stdout().lock();
        serde_json::to_writer(&mut out, &value).map_err(|e| e.to_string())?;
        out.write_all(b"\n").and_then(|_| out.flush()).map_err(|e| e.to_string())
    }
}

/// Both RPC and AccessKit consume this inventory of the currently drawn controls.
#[cfg(any(feature = "gui", test))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Control {
    pub id: String,
    pub name: String,
    pub role: String,
    pub rect: [f32; 4],
    /// Eligibility is authoritative where the panel supplies it, unknown elsewhere.
    pub enabled: Option<bool>,
    pub value: Option<String>,
    pub focused: bool,
    pub actions: Vec<String>,
    #[serde(skip)]
    pub hit: String,
}

#[cfg(any(feature = "gui", test))]
impl Control {
    pub fn center(&self) -> (f32, f32) {
        (self.rect[0] + self.rect[2] / 2.0, self.rect[1] + self.rect[3] / 2.0)
    }
}

#[cfg(any(feature = "gui", test))]
#[derive(Default)]
pub struct Tree {
    pub controls: Vec<Control>,
    /// Input-target version used to reject unsafe stale actions.
    pub revision: u64,
    /// Full content version, including labels, for accessibility publication.
    pub content_revision: u64,
}
#[cfg(any(feature = "gui", test))]
impl Tree {
    pub fn update(&mut self, controls: Vec<Control>) {
        if self.controls != controls {
            self.content_revision += 1;
        }
        // Read-only labels (including fading notices and hover tooltips) do not
        // change input targets. Geometry, eligibility and text-input changes do.
        if !self.controls.iter().filter(|n| n.role != "label").eq(controls.iter().filter(|n| n.role != "label")) {
            self.revision += 1;
        }
        self.controls = controls;
    }
    pub fn find(&self, id: &str) -> Result<&Control, String> {
        let mut matches = self.controls.iter().filter(|n| n.id == id);
        let node = matches.next().ok_or_else(|| format!("control absent or hidden: {id}"))?;
        if matches.next().is_some() {
            return Err(format!("ambiguous control id: {id}"));
        }
        if node.hit.is_empty() {
            return Err(format!("control has no pointer action: {id}"));
        }
        Ok(node)
    }
}

#[cfg(feature = "gui")]
pub fn plain_text(text: &str) -> String {
    let mut output = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '§' => {
                chars.next();
            }
            '£' => {
                for c in chars.by_ref() {
                    if c == '£' || c.is_whitespace() {
                        break;
                    }
                }
            }
            _ => output.push(c),
        }
    }
    output
}

#[cfg(feature = "gui")]
pub struct Pending {
    pub request: Request,
    pub ticket: u64,
    pub started: std::time::Instant,
    pub day_before: u32,
}

#[cfg(test)]
#[path = "automation_unit_tests.rs"]
mod tests;
