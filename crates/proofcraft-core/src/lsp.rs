//! Live connection to Lean's language server: goals at the cursor, errors and
//! progress while the text changes.
//!
//! No async runtime. One thread reads what Lean says, one writes, and the caller
//! polls: `set_text`, `set_cursor`, then `poll` on every frame and read `view`.
//! Nothing here waits for Lean.
//!
//! Lean's server runs code in the files it is given (`#eval` and friends). Text
//! that does so is held back until `allow_code` is called. See docs/EDITOR_DESIGN.md.

use crate::{audit, lean};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerState {
    /// Not started yet: no text so far, or the text needs permission to run code.
    Idle,
    Starting,
    Ready,
    /// Lean is not installed or could not be started. The text says what to do.
    Unavailable(String),
    /// Lean stopped again after an automatic restart. `restart` tries once more.
    Stopped(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// A message from Lean. Lines and columns count from 0, columns in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub severity: Severity,
    pub message: String,
}

/// What Lean has said about the current text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// Goals at the cursor. None: the cursor is not inside a tactic proof.
    pub goals: Option<Vec<String>>,
    /// The goals belong to an earlier text or cursor position; new ones are on the way.
    pub goal_stale: bool,
    pub diagnostics: Vec<Diagnostic>,
    /// Share of the lines Lean has checked so far (0 to 1). None: finished.
    pub checking: Option<f32>,
    /// Commands in the text that run code. Not empty: the text was not sent to Lean.
    pub blocked_by: Vec<String>,
}

enum Incoming {
    Message(Value),
    Exited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Initialize,
    Goal {
        version: i64,
        cursor: (usize, usize),
    },
}

struct Process {
    child: Child,
    to_server: Sender<Vec<u8>>,
    from_server: Receiver<Incoming>,
}

fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("content-length:") {
            len = v.trim().parse().ok()?;
        }
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).ok()?;
    // A message that is not JSON is skipped, it does not end the connection.
    Some(serde_json::from_slice(&body).unwrap_or(Value::Null))
}

impl Process {
    fn spawn(project_dir: Option<&Path>) -> std::result::Result<Self, String> {
        let mut cmd = lean::server_command(project_dir)?;
        lean::prepare_child(&mut cmd);
        if project_dir.is_none() {
            cmd.current_dir(std::env::temp_dir());
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not start Lean: {e}"))?;
        let (to_server, outbox) = mpsc::channel::<Vec<u8>>();
        let (inbox, from_server) = mpsc::channel();
        if let Some(mut stdin) = child.stdin.take() {
            std::thread::spawn(move || {
                for body in outbox {
                    let head = format!("Content-Length: {}\r\n\r\n", body.len());
                    let sent = stdin
                        .write_all(head.as_bytes())
                        .and_then(|()| stdin.write_all(&body))
                        .and_then(|()| stdin.flush());
                    if sent.is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(stdout) = child.stdout.take() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Some(msg) = read_message(&mut reader) {
                    if inbox.send(Incoming::Message(msg)).is_err() {
                        return;
                    }
                }
                let _ = inbox.send(Incoming::Exited);
            });
        }
        Ok(Self {
            child,
            to_server,
            from_server,
        })
    }

    fn send(&self, msg: &Value) {
        let _ = self.to_server.send(msg.to_string().into_bytes());
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        lean::kill_tree(&mut self.child);
        let _ = self.child.wait();
    }
}

/// `file:///C:/My%20Proofs/a.lean`
pub fn path_to_uri(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b) {
            uri.push(char::from(b));
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

/// Column in characters to column in UTF-16 units, which is what Lean counts.
pub fn to_utf16_col(line: &str, col: usize) -> usize {
    line.chars().take(col).map(char::len_utf16).sum()
}

pub fn from_utf16_col(line: &str, units: usize) -> usize {
    let mut seen = 0;
    for (i, c) in line.chars().enumerate() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16();
    }
    line.chars().count()
}

fn position(v: &Value) -> Option<(usize, usize)> {
    let line = usize::try_from(v.get("line")?.as_u64()?).ok()?;
    let character = usize::try_from(v.get("character")?.as_u64()?).ok()?;
    Some((line, character))
}

pub struct LeanSession {
    project_dir: Option<PathBuf>,
    uri: String,
    process: Option<Process>,
    state: ServerState,
    restarts: u32,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    /// The text as the caller has it, and as Lean has it (`version` counts the latter).
    text: String,
    sent_text: String,
    version: i64,
    opened: bool,
    text_dirty: bool,
    goal_dirty: bool,
    last_change: Instant,
    cursor: (usize, usize),
    code_allowed: bool,
    /// How long the text must rest before it is sent. Typing should not flood Lean.
    pub debounce: Duration,
    view: View,
}

impl LeanSession {
    /// `file`: where the text lives, if it has been saved. `project_dir`: a Lake project
    /// whose libraries (Mathlib) the text may use. Lean is started with the first text.
    pub fn new(file: Option<&Path>, project_dir: Option<&Path>) -> Self {
        let scratch = project_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir)
            .join("ProofcraftScratch.lean");
        Self {
            project_dir: project_dir.map(Path::to_path_buf),
            uri: path_to_uri(file.unwrap_or(&scratch)),
            process: None,
            state: ServerState::Idle,
            restarts: 0,
            next_id: 0,
            pending: HashMap::new(),
            text: String::new(),
            sent_text: String::new(),
            version: 0,
            opened: false,
            text_dirty: false,
            goal_dirty: false,
            last_change: Instant::now(),
            cursor: (0, 0),
            code_allowed: false,
            debounce: Duration::from_millis(150),
            view: View::default(),
        }
    }

    pub fn state(&self) -> &ServerState {
        &self.state
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn server_pid(&self) -> Option<u32> {
        self.process.as_ref().map(|p| p.child.id())
    }

    /// True while something is on its way: call `poll` again soon.
    pub fn busy(&self) -> bool {
        self.text_dirty
            || self.goal_dirty
            || self.view.goal_stale
            || self.view.checking.is_some()
            || self.state == ServerState::Starting
    }

    pub fn set_text(&mut self, text: &str) {
        if text != self.text {
            self.text = text.to_string();
            self.text_dirty = true;
            self.goal_dirty = true;
            self.view.goal_stale = true;
            self.last_change = Instant::now();
            self.restarts = 0;
        }
    }

    /// Line and column (in characters), both from 0.
    pub fn set_cursor(&mut self, line: usize, col: usize) {
        if (line, col) != self.cursor {
            self.cursor = (line, col);
            self.goal_dirty = true;
            self.view.goal_stale = true;
            self.last_change = Instant::now();
        }
    }

    /// The user accepts that this text runs code on the computer. Never call this for
    /// text that an AI wrote.
    pub fn allow_code(&mut self) {
        self.code_allowed = true;
        self.text_dirty = true;
        self.goal_dirty = true;
    }

    /// Takes the permission back, for example when the text is replaced by an AI's.
    pub fn forbid_code(&mut self) {
        self.code_allowed = false;
    }

    /// Starts Lean again after it stopped.
    pub fn restart(&mut self) {
        self.restarts = 0;
        self.start();
        self.text_dirty = true;
        self.goal_dirty = true;
        self.view.goal_stale = true;
    }

    fn start(&mut self) {
        self.process = None;
        self.pending.clear();
        self.opened = false;
        match Process::spawn(self.project_dir.as_deref()) {
            Ok(process) => {
                self.next_id += 1;
                self.pending.insert(self.next_id, Pending::Initialize);
                process.send(&json!({"jsonrpc": "2.0", "id": self.next_id, "method": "initialize", "params": {
                    "processId": std::process::id(), "rootUri": Value::Null, "capabilities": {}}}));
                self.process = Some(process);
                self.state = ServerState::Starting;
            }
            Err(why) => self.state = ServerState::Unavailable(why),
        }
    }

    fn notify(&self, method: &str, params: Value) {
        if let Some(p) = &self.process {
            p.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
        }
    }

    /// Takes in what Lean has said and sends what is due. Returns true if `view` or
    /// `state` changed. Call it on every frame; it never waits.
    pub fn poll(&mut self) -> bool {
        let before = (self.view.clone(), self.state.clone());
        let mut incoming = Vec::new();
        if let Some(p) = &self.process {
            incoming.extend(p.from_server.try_iter());
        }
        for item in incoming {
            match item {
                Incoming::Message(msg) => self.handle(&msg),
                Incoming::Exited => self.exited(),
            }
        }
        if (self.text_dirty || self.goal_dirty) && self.last_change.elapsed() >= self.debounce {
            self.send_due();
        }
        before != (self.view.clone(), self.state.clone())
    }

    fn exited(&mut self) {
        self.process = None;
        self.pending.clear();
        self.opened = false;
        self.view.goal_stale = true;
        self.view.checking = None;
        if self.restarts == 0 {
            self.restarts = 1;
            self.start();
            self.text_dirty = true;
            self.goal_dirty = true;
        } else {
            self.view.goal_stale = false;
            self.view.goals = None;
            self.state = ServerState::Stopped(
                "Lean stopped twice on this text. Change the text or start Lean again.".to_string(),
            );
        }
    }

    fn send_due(&mut self) {
        self.view.blocked_by = if self.code_allowed {
            Vec::new()
        } else {
            audit::code_execution(&self.text)
        };
        if !self.view.blocked_by.is_empty() {
            // Lean keeps the last harmless text. Nothing is shown for this one.
            self.text_dirty = false;
            self.goal_dirty = false;
            self.view.goals = None;
            self.view.goal_stale = false;
            self.view.diagnostics.clear();
            self.view.checking = None;
            return;
        }
        if self.state == ServerState::Idle {
            self.start();
        }
        if self.state != ServerState::Ready {
            return;
        }
        if self.text_dirty || !self.opened {
            self.version += 1;
            let doc = json!({"uri": self.uri, "version": self.version});
            if self.opened {
                self.notify(
                    "textDocument/didChange",
                    json!({"textDocument": doc, "contentChanges": [{"text": self.text}]}),
                );
            } else {
                // dependencyBuildMode never: opening a file must not start a build.
                self.notify(
                    "textDocument/didOpen",
                    json!({"textDocument": {"uri": self.uri, "languageId": "lean4", "version": self.version, "text": self.text},
                           "dependencyBuildMode": "never"}),
                );
                self.opened = true;
            }
            self.sent_text = self.text.clone();
            self.text_dirty = false;
            self.goal_dirty = true;
            self.view.checking = Some(0.0);
        }
        if self.goal_dirty {
            let (line, col) = self.cursor;
            let units = to_utf16_col(self.sent_text.lines().nth(line).unwrap_or(""), col);
            self.next_id += 1;
            self.pending.insert(
                self.next_id,
                Pending::Goal {
                    version: self.version,
                    cursor: self.cursor,
                },
            );
            if let Some(p) = &self.process {
                p.send(&json!({"jsonrpc": "2.0", "id": self.next_id, "method": "$/lean/plainGoal", "params": {
                    "textDocument": {"uri": self.uri}, "position": {"line": line, "character": units}}}));
            }
            self.goal_dirty = false;
        }
    }

    fn handle(&mut self, msg: &Value) {
        let method = msg.get("method").and_then(Value::as_str);
        let id = msg.get("id");
        match (method, id) {
            (Some(_), Some(id)) => {
                // A question from Lean to the editor. We offer nothing, but answer.
                if let Some(p) = &self.process {
                    p.send(&json!({"jsonrpc": "2.0", "id": id, "result": Value::Null}));
                }
            }
            (None, Some(id)) => {
                let Some(pending) = id.as_u64().and_then(|i| self.pending.remove(&i)) else {
                    return;
                };
                match pending {
                    Pending::Initialize => {
                        self.notify("initialized", json!({}));
                        self.state = ServerState::Ready;
                        self.text_dirty = true;
                    }
                    Pending::Goal { version, cursor } => {
                        let current = version == self.version
                            && cursor == self.cursor
                            && !self.text_dirty
                            && !self.goal_dirty;
                        if current {
                            self.view.goals = msg
                                .get("result")
                                .and_then(|r| r.get("goals"))
                                .and_then(Value::as_array)
                                .map(|goals| {
                                    goals
                                        .iter()
                                        .filter_map(|g| g.as_str().map(ToString::to_string))
                                        .collect()
                                });
                            self.view.goal_stale = false;
                        }
                    }
                }
            }
            (Some("textDocument/publishDiagnostics"), None) => self.diagnostics(msg.get("params")),
            (Some("$/lean/fileProgress"), None) => self.progress(msg.get("params")),
            _ => {}
        }
    }

    fn is_current(&self, uri: Option<&Value>, version: Option<&Value>) -> bool {
        uri.and_then(Value::as_str) == Some(self.uri.as_str())
            && version
                .and_then(Value::as_i64)
                .is_none_or(|v| v == self.version)
    }

    fn diagnostics(&mut self, params: Option<&Value>) {
        let Some(params) = params else { return };
        if !self.is_current(params.get("uri"), params.get("version")) {
            return;
        }
        let lines: Vec<&str> = self.sent_text.lines().collect();
        let chars = |(line, units): (usize, usize)| {
            (
                line,
                from_utf16_col(lines.get(line).copied().unwrap_or(""), units),
            )
        };
        let items = params.get("diagnostics").and_then(Value::as_array);
        self.view.diagnostics = items
            .into_iter()
            .flatten()
            .filter_map(|d| {
                let range = d.get("range")?;
                let (line, col) = chars(position(range.get("start")?)?);
                let (end_line, end_col) = chars(position(range.get("end")?)?);
                Some(Diagnostic {
                    line,
                    col,
                    end_line,
                    end_col,
                    severity: match d.get("severity").and_then(Value::as_u64) {
                        Some(1) | None => Severity::Error,
                        Some(2) => Severity::Warning,
                        Some(_) => Severity::Info,
                    },
                    message: d.get("message")?.as_str()?.to_string(),
                })
            })
            .collect();
    }

    fn progress(&mut self, params: Option<&Value>) {
        let Some(params) = params else { return };
        let doc = params.get("textDocument");
        if !self.is_current(
            doc.and_then(|d| d.get("uri")),
            doc.and_then(|d| d.get("version")),
        ) {
            return;
        }
        let first = params
            .get("processing")
            .and_then(Value::as_array)
            .and_then(|ranges| {
                ranges
                    .iter()
                    .filter_map(|r| position(r.get("range")?.get("start")?))
                    .map(|(line, _)| line)
                    .min()
            });
        let total = self.sent_text.lines().count().max(1);
        self.view.checking = first.map(|line| (line as f32 / total as f32).min(1.0));
    }
}

#[cfg(test)]
#[path = "lsp_tests.rs"]
mod tests;
