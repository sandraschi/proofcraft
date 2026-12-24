//! The "Lean Editor" tab: a Lean file on the left, the goal at the cursor and Lean's
//! messages on the right (docs/EDITOR_DESIGN.md, step 2).
//!
//! Nothing here says "proved". No errors in the editor only means that Lean has no
//! complaint about the text; whether a theorem is proved is the audit's call.

use crate::editor_widget::LeanEditor;
use crate::theme::{Palette, Skin};
use eframe::egui::{self, Key, RichText, Stroke};
use proofcraft_core::document::{first_line_with, AuditState, Document};
use proofcraft_core::lsp::{Diagnostic, LeanSession, ServerState, Severity, View};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What a new text starts with: something to put the cursor into.
pub const STARTER: &str = "\
-- Put the cursor inside the proof and watch the goal on the right.
-- Symbols: type \\and and a space to get \u{2227}, \\to for \u{2192}, \\R for \u{211d}.
theorem and_swap (p q : Prop) (hp : p) (hq : q) : q \u{2227} p := by
  constructor
  \u{b7} exact hq
  \u{b7} exact hp
";

/// Unsaved text is copied to the draft this long after the last change.
const DRAFT_DELAY: Duration = Duration::from_secs(2);

/// Something the user asked for that would throw unsaved text away.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    New,
    Open(PathBuf),
}

pub struct EditorTab {
    data_dir: PathBuf,
    doc: Document,
    editor: LeanEditor,
    /// Lean for this file. Started when the tab is first shown, not with the app:
    /// with Mathlib it needs about 4 GB of memory.
    session: Option<LeanSession>,
    seen_version: u64,
    sent_cursor: Option<(usize, usize)>,
    notice: Option<String>,
    pending: Option<Pending>,
    draft_due: Option<Instant>,
    /// Where the text and the status line were drawn in the last frame.
    drawn: Option<(egui::Rect, egui::Rect)>,
}

impl EditorTab {
    /// `data_dir`: the app's own folder, where the draft of unsaved text is kept.
    pub fn new(data_dir: PathBuf) -> Self {
        let (doc, notice) = match Document::restore_draft(&data_dir) {
            Some(doc) => {
                let notice = format!(
                    "Unsaved text of {} from last time is back. Save it to keep it.",
                    doc.title()
                );
                (doc, Some(notice))
            }
            None => (Document::with_text(STARTER), None),
        };
        let editor = LeanEditor::new(doc.text());
        let seen_version = editor.version();
        Self {
            data_dir,
            doc,
            editor,
            session: None,
            seen_version,
            sent_cursor: None,
            notice,
            pending: None,
            draft_due: None,
            drawn: None,
        }
    }

    #[cfg(test)]
    fn doc(&self) -> &Document {
        &self.doc
    }

    /// What Lean has said so far. None before the tab was first shown.
    pub fn lean(&self) -> Option<(&ServerState, &View)> {
        self.session.as_ref().map(|s| (s.state(), s.view()))
    }

    /// For pictures: a text and a cursor position without going through a file.
    #[cfg(test)]
    pub fn load_for_picture(&mut self, text: &str, line: usize, col: usize) {
        self.editor.load(text);
        self.editor.go_to(line, col);
    }

    fn replace_doc(&mut self, doc: Document) {
        self.editor.load(doc.text());
        self.seen_version = self.editor.version();
        self.doc = doc;
        // Lean is tied to one file and its project; the next frame starts a new one.
        // This also takes back any permission to run code.
        self.session = None;
        self.sent_cursor = None;
        self.pending = None;
        self.draft_due = None;
        Document::clear_draft(&self.data_dir);
    }

    pub fn new_file(&mut self) {
        self.replace_doc(Document::with_text(STARTER));
        self.notice = None;
    }

    pub fn open_path(&mut self, path: &Path) {
        match Document::open(path) {
            Ok(doc) => {
                self.replace_doc(doc);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }

    /// Saves to the file the text already has. False if it has none yet, or on an error
    /// (which is then shown).
    pub fn save(&mut self) -> bool {
        self.take_in_edits();
        match self.doc.save() {
            Ok(()) => {
                self.saved();
                true
            }
            Err(e) => {
                self.notice = Some(e);
                false
            }
        }
    }

    pub fn save_to(&mut self, path: &Path) -> bool {
        self.take_in_edits();
        let project_before = self.doc.project_dir();
        match self.doc.save_as(path) {
            Ok(()) => {
                self.saved();
                if self.doc.project_dir() != project_before {
                    // The file moved into another project: other libraries apply.
                    self.session = None;
                    self.sent_cursor = None;
                }
                true
            }
            Err(e) => {
                self.notice = Some(e);
                false
            }
        }
    }

    fn saved(&mut self) {
        self.notice = None;
        self.draft_due = None;
        Document::clear_draft(&self.data_dir);
    }

    /// Copies what was typed since the last look into the document.
    fn take_in_edits(&mut self) -> bool {
        let version = self.editor.version();
        if version == self.seen_version {
            return false;
        }
        self.seen_version = version;
        let changed = self.doc.set_text(&self.editor.text());
        if changed {
            self.draft_due = Some(Instant::now() + DRAFT_DELAY);
        }
        changed
    }

    /// One round of housekeeping: edits go to the document and to Lean, Lean's answers
    /// come back as marks, the draft is written when due. Never waits. Returns true
    /// while something is on its way, so that the caller looks again soon.
    pub fn tick(&mut self) -> bool {
        let changed = self.take_in_edits();
        let cursor = self.editor.cursor();
        let session = match &mut self.session {
            Some(session) => {
                if changed {
                    session.set_text(self.doc.text());
                }
                session
            }
            None => {
                let project = self.doc.project_dir();
                let mut session = LeanSession::new(self.doc.path(), project.as_deref());
                session.set_text(self.doc.text());
                self.sent_cursor = None;
                self.session.insert(session)
            }
        };
        if self.sent_cursor != Some(cursor) {
            session.set_cursor(cursor.0, cursor.1);
            self.sent_cursor = Some(cursor);
        }
        if session.poll() {
            self.editor.set_marks(&session.view().diagnostics);
        }
        let busy = session.busy();
        if self.draft_due.is_some_and(|due| Instant::now() >= due) {
            self.write_draft();
        }
        busy || self.draft_due.is_some()
    }

    fn write_draft(&mut self) {
        self.draft_due = None;
        if let Err(e) = self.doc.store_draft(&self.data_dir) {
            self.notice = Some(e);
        }
    }

    fn ask(&mut self, wish: Pending) {
        self.take_in_edits();
        if self.doc.is_dirty() {
            self.pending = Some(wish);
        } else {
            self.carry_out(wish);
        }
    }

    fn carry_out(&mut self, wish: Pending) {
        match wish {
            Pending::New => self.new_file(),
            Pending::Open(path) => self.open_path(&path),
        }
    }

    fn save_with_dialog(&mut self) -> bool {
        if self.doc.path().is_some() {
            return self.save();
        }
        self.save_as_with_dialog()
    }

    fn save_as_with_dialog(&mut self) -> bool {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Lean", &["lean"])
            .set_file_name(self.doc.title());
        if let Some(dir) = self.doc.path().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        match dialog.save_file() {
            Some(path) => self.save_to(&path),
            None => false,
        }
    }

    fn open_with_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("Lean", &["lean"]);
        if let Some(dir) = self.doc.path().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.ask(Pending::Open(path));
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, skin: Skin, pal: &Palette) {
        if self.tick() {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        let (open_key, save_key) = ui.input(|i| {
            (
                i.modifiers.command && i.key_pressed(Key::O),
                i.modifiers.command && i.key_pressed(Key::S),
            )
        });
        let mut save = save_key;

        ui.horizontal(|ui| {
            if ui.button("New").clicked() {
                self.ask(Pending::New);
            }
            if ui
                .button("Open...")
                .on_hover_text("Open a Lean file (Ctrl+O)")
                .clicked()
                || open_key
            {
                self.open_with_dialog();
            }
            if ui
                .button("Save")
                .on_hover_text("Save the file (Ctrl+S)")
                .clicked()
            {
                save = true;
            }
            if ui.button("Save as...").clicked() {
                self.save_as_with_dialog();
            }
            ui.separator();
            ui.label(RichText::new(self.doc.title()).strong().color(pal.text));
            if self.doc.is_dirty() {
                ui.label(RichText::new("not saved").color(pal.warn));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(self.project_label()).color(pal.muted))
                    .on_hover_text(
                        "A file inside a Lake project can use that project's libraries, \
                         such as Mathlib. Any other file gets Lean's own library only.",
                    );
            });
        });

        self.bars(ui, pal);

        let status = egui::Panel::bottom("editor_status")
            .show(ui, |ui| self.status_line(ui, pal))
            .response
            .rect;
        egui::Panel::right("editor_side")
            .default_size(360.0)
            .min_size(220.0)
            .show(ui, |ui| self.side(ui, pal));

        // The text takes what the panels above left over.
        let events = egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                let height = ui.available_height().max(120.0);
                self.editor.show(ui, skin, height)
            })
            .inner;
        self.drawn = events.rect.map(|text| (text, status));
        if events.save || save {
            self.save_with_dialog();
        }
    }

    fn project_label(&self) -> String {
        match self.doc.project_dir() {
            Some(dir) => format!(
                "Project: {}",
                dir.file_name().map_or_else(
                    || dir.display().to_string(),
                    |n| n.to_string_lossy().to_string()
                )
            ),
            None => "No project: Lean's own library only".to_string(),
        }
    }

    /// The lines between the buttons and the text that ask for a decision.
    fn bars(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        if let Some(text) = self.notice.clone() {
            bar(ui, pal.accent, |ui| {
                ui.label(RichText::new(text).color(pal.text));
                if ui.button("OK").clicked() {
                    self.notice = None;
                }
            });
        }

        if let Some(wish) = self.pending.clone() {
            bar(ui, pal.warn, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} has changes that are not saved.",
                        self.doc.title()
                    ))
                    .color(pal.text),
                );
                if ui.button("Save first").clicked() && self.save_with_dialog() {
                    self.carry_out(wish.clone());
                }
                if ui.button("Throw the changes away").clicked() {
                    self.carry_out(wish.clone());
                }
                if ui.button("Cancel").clicked() {
                    self.pending = None;
                }
            });
        }

        let Some(session) = &mut self.session else {
            return;
        };
        let blocked = session.view().blocked_by.clone();
        if !blocked.is_empty() {
            let what = runs_code_message(self.doc.text(), &blocked);
            bar(ui, pal.warn, |ui| {
                ui.label(RichText::new(what).color(pal.text));
                if ui
                    .button("Run Lean anyway")
                    .on_hover_text(
                        "Lean will carry out these commands on this computer. \
                         Only do this for a file you trust.",
                    )
                    .clicked()
                {
                    session.allow_code();
                }
            });
        }
        match session.state().clone() {
            ServerState::Unavailable(why) => bar(ui, pal.warn, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Lean is not available, so there are no goals or messages. \
                         Editing and saving work. {why}"
                    ))
                    .color(pal.text),
                );
                if ui.button("Try again").clicked() {
                    session.restart();
                }
            }),
            ServerState::Stopped(why) => bar(ui, pal.fail, |ui| {
                ui.label(RichText::new(format!("Lean stopped. {why}")).color(pal.text));
                if ui.button("Restart Lean").clicked() {
                    session.restart();
                }
            }),
            ServerState::Idle | ServerState::Starting | ServerState::Ready => {}
        }
    }

    fn side(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let empty = View::default();
        let (state, view) = self.lean().unwrap_or((&ServerState::Idle, &empty));
        let mut jump = None;

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Goal at the cursor").strong().color(pal.text));
            if view.goal_stale && view.goals.is_some() {
                ui.label(RichText::new("updating").small().color(pal.warn));
            }
        });
        let goal_height = (ui.available_height() * 0.5).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("editor_goals")
            .max_height(goal_height)
            .auto_shrink([false, false])
            .show(ui, |ui| match &view.goals {
                Some(goals) if goals.is_empty() => {
                    ui.label(
                        RichText::new("No goals are left at this point of the proof.")
                            .color(pal.muted),
                    );
                }
                Some(goals) => {
                    let color = if view.goal_stale { pal.muted } else { pal.text };
                    for (i, goal) in goals.iter().enumerate() {
                        if goals.len() > 1 {
                            ui.label(
                                RichText::new(format!("Goal {} of {}", i + 1, goals.len()))
                                    .small()
                                    .color(pal.muted),
                            );
                        }
                        egui::Frame::new()
                            .fill(pal.card)
                            .stroke(Stroke::new(1.0, pal.border))
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(goal).monospace().color(color));
                            });
                        ui.add_space(4.0);
                    }
                }
                None => {
                    ui.label(RichText::new(no_goal_reason(state, view)).color(pal.muted));
                }
            });

        ui.separator();
        ui.label(RichText::new("Messages from Lean").strong().color(pal.text));
        egui::ScrollArea::vertical()
            .id_salt("editor_messages")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if view.diagnostics.is_empty() {
                    ui.label(RichText::new(no_message_reason(state, view)).color(pal.muted));
                }
                for d in sorted(&view.diagnostics) {
                    let (word, color) = match d.severity {
                        Severity::Error => ("error", pal.fail),
                        Severity::Warning => ("warning", pal.warn),
                        Severity::Info => ("note", pal.accent),
                    };
                    let head = format!("Line {}: {word}", d.line + 1);
                    if ui
                        .link(RichText::new(head).strong().color(color))
                        .on_hover_text("Go to this place")
                        .clicked()
                    {
                        jump = Some((d.line, d.col));
                    }
                    ui.label(RichText::new(&d.message).monospace().color(pal.text));
                    ui.add_space(6.0);
                }
            });

        if let Some((line, col)) = jump {
            self.editor.go_to(line, col);
        }
    }

    fn status_line(&self, ui: &mut egui::Ui, pal: &Palette) {
        let empty = View::default();
        let (state, view) = self.lean().unwrap_or((&ServerState::Idle, &empty));
        ui.horizontal(|ui| {
            let (line, col) = self.editor.cursor();
            ui.label(
                RichText::new(format!("Line {}, column {}", line + 1, col + 1)).color(pal.muted),
            );
            ui.separator();
            ui.label(RichText::new(lean_status(state, view)).color(pal.muted));
            let (errors, warnings) = counts(&view.diagnostics);
            if errors + warnings > 0 {
                ui.separator();
                let color = if errors > 0 { pal.fail } else { pal.warn };
                ui.label(RichText::new(count_text(errors, warnings)).color(color));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (text, color) = match self.doc.audit() {
                    AuditState::NotAudited => ("not audited", pal.muted),
                    AuditState::Passed => ("audit passed", pal.pass),
                    AuditState::Failed => ("audit failed", pal.fail),
                };
                ui.label(RichText::new(text).strong().color(color))
                    .on_hover_text(
                        "No errors here does not mean proved. Only the audit decides that: \
                         it checks for sorry, invented axioms and changed statements. \
                         The audit of this text is not built into the editor yet; \
                         use the check in the Verified Ledger tab.",
                    );
            });
        });
    }
}

impl Drop for EditorTab {
    /// Unsaved text must survive closing the app.
    fn drop(&mut self) {
        self.take_in_edits();
        let _ = self.doc.store_draft(&self.data_dir);
    }
}

/// A coloured line with a message and its buttons.
fn bar(ui: &mut egui::Ui, color: egui::Color32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(color.linear_multiply(0.16))
        .stroke(Stroke::new(1.0, color))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(add);
        });
}

fn sorted(diagnostics: &[Diagnostic]) -> Vec<&Diagnostic> {
    let mut list: Vec<&Diagnostic> = diagnostics.iter().collect();
    list.sort_by_key(|d| (d.line, d.col));
    list
}

fn counts(diagnostics: &[Diagnostic]) -> (usize, usize) {
    let of = |s: Severity| diagnostics.iter().filter(|d| d.severity == s).count();
    (of(Severity::Error), of(Severity::Warning))
}

fn count_text(errors: usize, warnings: usize) -> String {
    let n = |count: usize, word: &str| match count {
        0 => None,
        1 => Some(format!("1 {word}")),
        _ => Some(format!("{count} {word}s")),
    };
    [n(errors, "error"), n(warnings, "warning")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}

/// "This file runs code on your computer (`#eval`, line 12). ..."
pub fn runs_code_message(text: &str, blocked: &[String]) -> String {
    let places: Vec<String> = blocked
        .iter()
        .map(|word| match first_line_with(text, word) {
            Some(line) => format!("`{word}`, line {}", line + 1),
            None => format!("`{word}`"),
        })
        .collect();
    format!(
        "This file runs code on your computer ({}). Lean has not been given this text.",
        places.join("; ")
    )
}

fn lean_status(state: &ServerState, view: &View) -> String {
    match state {
        ServerState::Idle if !view.blocked_by.is_empty() => {
            "Lean is waiting for your permission".to_string()
        }
        ServerState::Idle => "Lean has not started yet".to_string(),
        ServerState::Starting => {
            "Lean is starting. With Mathlib the first time can take a few minutes.".to_string()
        }
        ServerState::Ready => match view.checking {
            Some(share) => format!("Lean is checking: {:.0} %", share * 100.0),
            None => "Lean has read the whole file".to_string(),
        },
        ServerState::Unavailable(_) => "Lean is not available".to_string(),
        ServerState::Stopped(_) => "Lean stopped".to_string(),
    }
}

fn no_goal_reason(state: &ServerState, view: &View) -> &'static str {
    match state {
        ServerState::Idle if !view.blocked_by.is_empty() => {
            "No goals: Lean has not been given this text."
        }
        ServerState::Idle | ServerState::Starting => "Waiting for Lean.",
        ServerState::Ready if view.checking.is_some() || view.goal_stale => "Waiting for Lean.",
        ServerState::Ready => "The cursor is not inside a proof.",
        ServerState::Unavailable(_) | ServerState::Stopped(_) => "No goals: Lean is not running.",
    }
}

fn no_message_reason(state: &ServerState, view: &View) -> &'static str {
    match state {
        ServerState::Ready if view.checking.is_none() => {
            "Lean has no complaints. That alone does not make a theorem proved."
        }
        ServerState::Ready | ServerState::Starting => "Lean is still reading.",
        ServerState::Idle | ServerState::Unavailable(_) | ServerState::Stopped(_) => "Nothing yet.",
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::theme::{apply_skin, palette, UiPrefs};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let dir =
                std::env::temp_dir().join(format!("pc-tab-{}-{n}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn lean_installed() -> bool {
        proofcraft_core::lean::resolve_lean_exe().is_some()
    }

    /// Runs `tick` until `done` says so. Lean answers within seconds once it is up.
    fn wait_for(tab: &mut EditorTab, what: &str, done: impl Fn(&EditorTab) -> bool) {
        let start = Instant::now();
        loop {
            tab.tick();
            if done(tab) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "waited two minutes for: {what}. Lean says: {:?}",
                tab.lean()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn settled(tab: &EditorTab) -> bool {
        tab.lean()
            .is_some_and(|(s, v)| *s == ServerState::Ready && v.checking.is_none())
    }

    #[test]
    fn a_fresh_tab_shows_the_starter_and_has_nothing_to_save() {
        let tmp = TempDir::new();
        let tab = EditorTab::new(tmp.0.clone());
        assert_eq!(tab.doc().text(), STARTER);
        assert!(!tab.doc().is_dirty());
        assert!(
            tab.lean().is_none(),
            "Lean must not start before the tab is shown"
        );
        assert!(tab.notice.is_none());
    }

    #[test]
    fn the_starter_is_valid_lean_and_has_a_goal_inside_the_proof() {
        if !lean_installed() {
            return;
        }
        let tmp = TempDir::new();
        let mut tab = EditorTab::new(tmp.0.clone());
        tab.editor.go_to(4, 4);
        wait_for(&mut tab, "the starter to be read", settled);
        let (_, view) = tab.lean().unwrap();
        assert!(view.diagnostics.is_empty(), "{:?}", view.diagnostics);
        wait_for(&mut tab, "a goal in the starter", |t| {
            t.lean()
                .is_some_and(|(_, v)| v.goals.is_some() && !v.goal_stale)
        });
        let (_, view) = tab.lean().unwrap();
        let goals = view.goals.clone().unwrap();
        assert!(goals.iter().any(|g| g.contains("\u{22a2}")), "{goals:?}");
    }

    #[test]
    fn opening_a_file_shows_it_and_a_missing_file_is_explained() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", "theorem a : True := trivial\n");
        let mut tab = EditorTab::new(tmp.0.join("data"));
        tab.open_path(&path);
        assert_eq!(tab.editor.text(), "theorem a : True := trivial\n");
        assert_eq!(tab.doc().title(), "a.lean");
        assert!(tab.notice.is_none());

        tab.open_path(&tmp.0.join("gone.lean"));
        assert!(tab
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("gone.lean")));
        assert_eq!(tab.doc().title(), "a.lean", "the open file stays");
    }

    #[test]
    fn what_is_typed_reaches_the_file_on_saving() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", "old\n");
        let mut tab = EditorTab::new(tmp.0.join("data"));
        tab.open_path(&path);
        tab.editor.load("new text\n");
        tab.take_in_edits();
        assert!(tab.doc().is_dirty());
        assert!(tab.save());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new text\n");
        assert!(!tab.doc().is_dirty());
    }

    #[test]
    fn a_text_without_a_file_is_not_saved_silently() {
        let tmp = TempDir::new();
        let mut tab = EditorTab::new(tmp.0.clone());
        tab.editor.load("x\n");
        assert!(!tab.save());
        assert!(tab.notice.is_some());
        let path = tmp.0.join("named.lean");
        assert!(tab.save_to(&path));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x\n");
        assert_eq!(tab.doc().title(), "named.lean");
        assert!(tab.notice.is_none());
    }

    #[test]
    fn unsaved_text_survives_closing_the_tab() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", "on disk\n");
        let data = tmp.0.join("data");
        {
            let mut tab = EditorTab::new(data.clone());
            tab.open_path(&path);
            tab.editor.load("on disk\nand more\n");
        }
        let tab = EditorTab::new(data.clone());
        assert_eq!(tab.doc().text(), "on disk\nand more\n");
        assert_eq!(tab.editor.text(), "on disk\nand more\n");
        assert_eq!(tab.doc().path(), Some(path.as_path()));
        assert!(tab.doc().is_dirty());
        assert!(tab.notice.as_deref().is_some_and(|n| n.contains("a.lean")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "on disk\n");
    }

    #[test]
    fn saving_removes_the_draft() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", "x\n");
        let data = tmp.0.join("data");
        {
            let mut tab = EditorTab::new(data.clone());
            tab.open_path(&path);
            tab.editor.load("y\n");
            tab.take_in_edits();
            tab.write_draft();
            assert!(Document::restore_draft(&data).is_some());
            assert!(tab.save());
            assert!(Document::restore_draft(&data).is_none());
        }
        let tab = EditorTab::new(data);
        assert_eq!(tab.doc().text(), STARTER, "nothing was unsaved");
    }

    #[test]
    fn the_draft_is_written_a_moment_after_typing_stops() {
        let tmp = TempDir::new();
        let mut tab = EditorTab::new(tmp.0.clone());
        tab.editor.load("typed\n");
        tab.take_in_edits();
        assert!(tab.draft_due.is_some());
        assert!(
            Document::restore_draft(&tmp.0).is_none(),
            "not on every key"
        );
        tab.draft_due = Some(Instant::now());
        tab.tick();
        assert_eq!(
            Document::restore_draft(&tmp.0).map(|d| d.text().to_string()),
            Some("typed\n".to_string())
        );
    }

    #[test]
    fn leaving_unsaved_text_needs_an_answer_first() {
        let tmp = TempDir::new();
        let path = tmp.file("other.lean", "other\n");
        let mut tab = EditorTab::new(tmp.0.join("data"));
        tab.editor.load("typed\n");
        tab.ask(Pending::Open(path.clone()));
        assert_eq!(tab.pending, Some(Pending::Open(path.clone())));
        assert_eq!(tab.editor.text(), "typed\n", "nothing is thrown away yet");

        tab.carry_out(Pending::Open(path));
        assert_eq!(tab.editor.text(), "other\n");
        assert!(tab.pending.is_none());

        tab.ask(Pending::New);
        assert!(tab.pending.is_none(), "a saved text can be left at once");
        assert_eq!(tab.editor.text(), STARTER);
    }

    #[test]
    fn an_error_is_listed_marked_and_goes_away_when_fixed() {
        if !lean_installed() {
            return;
        }
        let tmp = TempDir::new();
        let mut tab = EditorTab::new(tmp.0.clone());
        tab.editor.load("theorem t : 1 = 2 := by\n  rfl\n");
        wait_for(&mut tab, "the error", |t| {
            settled(t) && t.lean().is_some_and(|(_, v)| !v.diagnostics.is_empty())
        });
        let (_, view) = tab.lean().unwrap();
        assert_eq!(counts(&view.diagnostics), (1, 0), "{:?}", view.diagnostics);
        assert_eq!(view.diagnostics[0].line, 1);
        assert_eq!(tab.editor.mark_count(), 1);

        tab.editor.load("theorem t : 1 = 1 := by\n  rfl\n");
        wait_for(&mut tab, "the error to go", |t| {
            settled(t) && t.lean().is_some_and(|(_, v)| v.diagnostics.is_empty())
        });
        assert_eq!(tab.editor.mark_count(), 0);
        assert_eq!(
            tab.doc().audit(),
            AuditState::NotAudited,
            "no errors is not an audit"
        );
    }

    #[test]
    fn a_file_that_runs_code_is_held_back_until_allowed() {
        let tmp = TempDir::new();
        let path = tmp.file("run.lean", "def a := 1\n\n#eval a\n");
        let mut tab = EditorTab::new(tmp.0.join("data"));
        tab.open_path(&path);
        for _ in 0..20 {
            tab.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        let (state, view) = tab.lean().unwrap();
        assert_eq!(*state, ServerState::Idle);
        assert_eq!(view.blocked_by, vec!["#eval".to_string()]);
        assert!(tab.session.as_ref().unwrap().server_pid().is_none());
        let message = runs_code_message(tab.doc().text(), &view.blocked_by);
        assert!(message.contains("`#eval`, line 3"), "{message}");

        if !lean_installed() {
            return;
        }
        tab.session.as_mut().unwrap().allow_code();
        wait_for(&mut tab, "Lean to run the allowed file", settled);
        let (_, view) = tab.lean().unwrap();
        assert!(view.blocked_by.is_empty());
        assert!(
            view.diagnostics.iter().any(|d| d.message.trim() == "1"),
            "{:?}",
            view.diagnostics
        );

        // Another file needs its own permission.
        let second = tmp.file("run2.lean", "#eval 2\n");
        tab.open_path(&second);
        for _ in 0..20 {
            tab.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        let (state, view) = tab.lean().unwrap();
        assert_eq!(*state, ServerState::Idle);
        assert!(!view.blocked_by.is_empty());
    }

    #[test]
    fn the_wording_never_promises_a_proof() {
        let ready = View::default();
        assert!(no_message_reason(&ServerState::Ready, &ready).contains("does not make"));
        let all = [
            lean_status(&ServerState::Ready, &ready),
            no_goal_reason(&ServerState::Ready, &ready).to_string(),
            no_message_reason(&ServerState::Ready, &ready).to_string(),
        ];
        for text in all {
            let lower = text.to_lowercase();
            for word in ["verified", "correct", "success", "passed", "qed"] {
                assert!(!lower.contains(word), "`{text}` says `{word}`");
            }
        }
        assert_eq!(count_text(1, 0), "1 error");
        assert_eq!(count_text(2, 1), "2 errors, 1 warning");
        assert_eq!(count_text(0, 3), "3 warnings");
    }

    #[test]
    fn the_tab_draws_in_every_skin() {
        let tmp = TempDir::new();
        for skin in Skin::ALL {
            let ctx = egui::Context::default();
            apply_skin(
                &ctx,
                &UiPrefs {
                    skin,
                    zoom_factor: 1.0,
                    show_tab_bar: true,
                },
            );
            let pal = palette(skin);
            let mut tab = EditorTab::new(tmp.0.join(format!("{skin:?}")));
            tab.editor.load("def a := 1\n\n#eval a\n");
            tab.notice = Some("a notice".to_string());
            tab.pending = Some(Pending::New);
            for _ in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100.0, 700.0),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| tab.ui(ui, skin, &pal));
                });
                out.textures_delta.clear();
            }
            assert!(
                tab.lean().is_some(),
                "showing the tab starts the Lean session"
            );
            let (text, status) = tab.drawn.expect("the tab was drawn");
            assert!(
                !text.intersects(status),
                "{skin:?}: the text {text:?} covers the status line {status:?}"
            );
            assert!(status.width() > 800.0, "{skin:?}: status line {status:?}");
            assert!(text.height() > 300.0, "{skin:?}: text {text:?}");
        }
    }
}
