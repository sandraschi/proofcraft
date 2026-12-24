//! The text editor for Lean files. This is the only file that knows the
//! `egui-pop-editors` crate: if that crate breaks or dies, this file is rewritten
//! and nothing else (docs/EDITOR_DESIGN.md).

use crate::theme::{palette, Palette, Skin};
use eframe::egui::{self, Color32};
use egui_pop_core::theme::{ScopedTheme, ThemeSpec, Themes, Tokens};
use egui_pop_editors::buffer::{Buffer, Change, Pos};
use egui_pop_editors::highlight::{Highlighter, Kind, Run, Runs};
use egui_pop_editors::history::EditKind;
use egui_pop_editors::markers;
use egui_pop_editors::model::Why;
use egui_pop_editors::selection::Selection;
use egui_pop_editors::{CodeEditor, EditorState, Signal};
use proofcraft_core::lean_syntax::{tokenize_line, Tok};
use proofcraft_core::{lsp, symbols};
use std::ops::Range;
use std::sync::Arc;

/// What happened in the editor during one frame.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Events {
    pub changed: bool,
    /// Ctrl+S was pressed in the text.
    pub save: bool,
    /// Where the text was drawn.
    pub rect: Option<egui::Rect>,
}

pub struct LeanEditor {
    state: EditorState,
    theme: Option<(Skin, ScopedTheme)>,
    /// How much taller than its text the widget draws itself (its frame). Measured in
    /// each frame and taken off in the next, so that show keeps to its height.
    chrome: f32,
}

impl LeanEditor {
    pub fn new(text: &str) -> Self {
        let state = EditorState::new("proofcraft-lean", text)
            .highlighter(Box::new(LeanHighlighter::default()))
            .indent_with("  ");
        Self {
            state,
            theme: None,
            chrome: 0.0,
        }
    }

    pub fn text(&self) -> String {
        self.state.text()
    }

    /// Goes up with every change. Cheaper to compare than the text.
    pub fn version(&self) -> u64 {
        self.state.version()
    }

    /// Puts another file's text in. Undo does not go back across this.
    pub fn load(&self, text: &str) {
        self.state.load(text);
    }

    /// Line and column of the cursor, from 0, the column in characters.
    pub fn cursor(&self) -> (usize, usize) {
        let head = self.state.selection().head;
        (head.line, head.col)
    }

    /// Moves the cursor, scrolls there and takes the keyboard.
    pub fn go_to(&self, line: usize, col: usize) {
        let at = Pos { line, col };
        self.state.set_selection(Selection {
            anchor: at,
            head: at,
        });
        self.state.request_focus();
    }

    /// Shows Lean's messages in the text: a mark beside the line and an underline.
    pub fn set_marks(&self, diagnostics: &[lsp::Diagnostic]) {
        let marks = diagnostics
            .iter()
            .map(|d| {
                let severity = match d.severity {
                    lsp::Severity::Error => markers::Severity::Error,
                    lsp::Severity::Warning => markers::Severity::Warning,
                    lsp::Severity::Info => markers::Severity::Info,
                };
                // A message over several lines is underlined to the end of its first.
                let end = if d.end_line == d.line {
                    d.end_col
                } else {
                    usize::MAX / 2
                };
                markers::Diagnostic::new(d.line, severity, d.message.clone()).columns(d.col, end)
            })
            .collect();
        let _ = self.state.set_diagnostics(None, marks);
    }

    /// How many lines carry a mark.
    #[cfg(test)]
    pub fn mark_count(&self) -> usize {
        self.state.diagnostics().len()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, skin: Skin, height: f32) -> Events {
        let scoped = match &self.theme {
            Some((s, theme)) if *s == skin => theme.clone(),
            _ => {
                let theme = ScopedTheme::new(ui.ctx(), editor_tokens(skin));
                self.theme = Some((skin, theme.clone()));
                theme
            }
        };
        let top = ui.cursor().top();
        let text_height = (height - self.chrome).max(40.0);
        let out = scoped.show(ui, |ui| {
            CodeEditor::new()
                .label("Lean file")
                .height(text_height)
                // The tab has one status line for everything; a second one here would
                // also make the editor taller than height.
                .status(false)
                .assist(false)
                .show(ui, &self.state)
        });
        self.chrome = (ui.cursor().top() - top - text_height).clamp(0.0, 40.0);
        let mut events = Events {
            rect: Some(out.response.rect),
            ..Events::default()
        };
        for signal in out.signals {
            match signal {
                Signal::Changed { kind, .. } => {
                    events.changed = true;
                    if kind == EditKind::Typing.label() {
                        self.expand_symbol();
                    }
                }
                Signal::Saved { .. } => events.save = true,
                _ => {}
            }
        }
        events
    }

    /// `\and` followed by a space becomes `∧`. One Ctrl+Z brings `\and` back.
    fn expand_symbol(&self) {
        let selection = self.state.selection();
        if !selection.is_empty() {
            return;
        }
        let Pos { line, col } = selection.head;
        let before: String = self.state.lines(line, line + 1).chars().take(col).collect();
        let Some(found) = symbols::expansion(&before) else {
            return;
        };
        let cursor = Pos {
            line,
            col: col - (found.end - found.start) + found.text.chars().count(),
        };
        let _ = self.state.edit(
            None,
            vec![Change::new(
                Pos {
                    line,
                    col: found.start,
                },
                Pos {
                    line,
                    col: found.end,
                },
                found.text,
            )],
            Why::Edit(EditKind::Completion),
            Some(Selection {
                anchor: cursor,
                head: cursor,
            }),
            "symbol",
        );
    }
}

fn hex(c: Color32) -> serde_json::Value {
    serde_json::Value::String(format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()))
}

/// `share` of `b` mixed into `a`.
fn mix(a: Color32, b: Color32, share: f32) -> Color32 {
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * share).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// The editor's colours, all from proofcraft's own skin. Green is left out on purpose:
/// in this tab only a passed audit may be green.
fn token_colors(p: &Palette) -> Vec<(&'static str, Color32)> {
    let hover = mix(p.panel, p.text, 0.07);
    let selection = mix(p.panel, p.accent, 0.35);
    vec![
        ("surface.canvas", p.bg),
        ("surface.panel", p.panel),
        ("surface.raised", p.card),
        ("surface.hover", hover),
        ("surface.active", mix(p.panel, p.accent, 0.2)),
        ("surface.overlay", p.card),
        ("surface.sunken", p.bg),
        ("text.default", p.text),
        ("text.muted", p.muted),
        ("text.strong", p.text),
        ("border.default", p.border),
        ("border.strong", p.muted),
        ("accent.default", p.accent),
        ("accent.hover", p.accent),
        ("accent.active", p.accent),
        ("accent.subtle", mix(p.panel, p.accent, 0.25)),
        ("danger", p.fail),
        ("warning", p.warn),
        ("info", p.accent),
        ("focus.ring", p.accent),
        ("selection", selection),
        ("editor-frame.rest.fill", p.panel),
        ("editor.gutter", p.panel),
        ("editor.line-number", p.muted),
        ("editor.line-number-active", p.text),
        ("editor.current-line", hover),
        ("editor.selection", selection),
        ("editor.cursor", p.text),
        ("editor.indent-guide", p.border),
        ("editor.bracket", p.accent),
        ("editor.match", mix(p.panel, p.warn, 0.3)),
        ("editor.match-current", mix(p.panel, p.warn, 0.55)),
        ("editor.fold", p.muted),
        ("editor.error", p.fail),
        ("editor.warning", p.warn),
        ("editor.info", p.accent),
        ("syntax.plain", p.text),
        ("syntax.keyword", p.accent),
        ("syntax.function", mix(p.text, p.accent, 0.5)),
        ("syntax.type", mix(p.text, p.warn, 0.7)),
        ("syntax.comment", p.muted),
        ("syntax.string", p.warn),
        ("syntax.number", p.warn),
        ("syntax.constant", p.text),
        ("syntax.escape", p.warn),
        ("syntax.operator", p.text),
        ("syntax.punctuation", p.text),
        ("syntax.macro", p.warn),
        ("syntax.tag", p.text),
        ("syntax.invalid", p.fail),
    ]
}

fn editor_tokens(skin: Skin) -> Tokens {
    let base = match skin {
        Skin::Dark => "pop-dark",
        Skin::Light | Skin::IvoryProof => "pop-light",
    };
    let mut spec = ThemeSpec::new(base).alone();
    for (path, color) in token_colors(&palette(skin)) {
        spec = spec.override_token(path, hex(color));
    }
    Tokens::new(Themes::default().resolve(&spec))
}

fn kind_of(tok: Tok) -> Kind {
    match tok {
        Tok::Plain => Kind::Plain,
        Tok::Keyword => Kind::Keyword,
        Tok::Tactic => Kind::Function,
        Tok::Type => Kind::Type,
        Tok::Comment => Kind::Comment,
        Tok::String => Kind::String,
        Tok::Number => Kind::Number,
        Tok::Operator => Kind::Operator,
        Tok::Command => Kind::Macro,
        Tok::Sorry => Kind::Invalid,
    }
}

/// Colours Lean code line by line. `open_at[i]` is how many `/-` comments are open
/// where line `i` starts; it is known for a growing stretch from the top.
#[derive(Default)]
struct LeanHighlighter {
    open_at: Vec<u32>,
}

impl LeanHighlighter {
    /// Reads one more line from the top. False at the end of the text.
    fn step(&mut self, buffer: &Buffer) -> bool {
        if self.open_at.is_empty() {
            self.open_at.push(0);
        }
        let line = self.open_at.len() - 1;
        if line >= buffer.line_count() {
            return false;
        }
        let (_, after) = tokenize_line(buffer.line(line), self.open_at[line]);
        self.open_at.push(after);
        true
    }
}

impl Highlighter for LeanHighlighter {
    fn name(&self) -> String {
        "proofcraft: Lean".into()
    }

    fn edited(&mut self, line: usize) {
        self.open_at.truncate(line + 1);
    }

    fn highlight(
        &mut self,
        buffer: &Buffer,
        lines: Range<usize>,
        budget: usize,
    ) -> Vec<Option<Runs>> {
        let mut left = budget;
        while self.open_at.len() <= lines.start && left > 0 && self.step(buffer) {
            left -= 1;
        }
        lines
            .map(|i| {
                if i >= buffer.line_count() {
                    return None;
                }
                if self.open_at.len() == i {
                    self.step(buffer);
                }
                let depth = *self.open_at.get(i)?;
                let text = buffer.line(i);
                let (tokens, after) = tokenize_line(text, depth);
                if self.open_at.len() == i + 1 {
                    self.open_at.push(after);
                }
                let mut runs: Vec<Run> = tokens
                    .into_iter()
                    .map(|t| Run {
                        bytes: t.bytes,
                        kind: kind_of(t.kind),
                    })
                    .collect();
                if runs.is_empty() {
                    runs.push(Run {
                        bytes: 0..text.len(),
                        kind: Kind::Plain,
                    });
                }
                Some(Arc::from(runs))
            })
            .collect()
    }

    fn ready(&self, line: usize) -> bool {
        self.open_at.len() > line
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::theme::{apply_skin, UiPrefs};
    use egui_pop_editors::tokens::EditorTokens;

    fn ctx_for(skin: Skin) -> egui::Context {
        let ctx = egui::Context::default();
        apply_skin(
            &ctx,
            &UiPrefs {
                skin,
                zoom_factor: 1.0,
                show_tab_bar: true,
            },
        );
        ctx
    }

    /// One frame with the editor in it and these key strokes.
    fn frame(
        ctx: &egui::Context,
        editor: &mut LeanEditor,
        skin: Skin,
        events: Vec<egui::Event>,
    ) -> Events {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 600.0),
            )),
            ..Default::default()
        };
        input.events = events;
        let mut got = Events::default();
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                got = editor.show(ui, skin, 400.0);
            });
        });
        out.textures_delta.clear();
        got
    }

    fn type_text(ctx: &egui::Context, editor: &mut LeanEditor, text: &str) -> bool {
        let mut changed = false;
        for c in text.chars() {
            changed |= frame(
                ctx,
                editor,
                Skin::Dark,
                vec![egui::Event::Text(c.to_string())],
            )
            .changed;
        }
        changed
    }

    fn focused(text: &str) -> (egui::Context, LeanEditor) {
        let ctx = ctx_for(Skin::Dark);
        let mut editor = LeanEditor::new(text);
        editor.go_to(0, 0);
        frame(&ctx, &mut editor, Skin::Dark, vec![]);
        frame(&ctx, &mut editor, Skin::Dark, vec![]);
        (ctx, editor)
    }

    fn luminance(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn typing_reaches_the_text_and_is_reported() {
        let (ctx, mut editor) = focused("");
        assert!(type_text(&ctx, &mut editor, "example"));
        assert_eq!(editor.text(), "example");
        assert_eq!(editor.cursor(), (0, 7));
    }

    #[test]
    fn a_symbol_name_becomes_the_symbol_when_a_space_follows() {
        let (ctx, mut editor) = focused("");
        type_text(&ctx, &mut editor, "p \\and");
        assert_eq!(editor.text(), "p \\and", "not before the name is finished");
        type_text(&ctx, &mut editor, " q");
        assert_eq!(editor.text(), "p ∧ q");
        assert_eq!(editor.cursor(), (0, 5));
    }

    #[test]
    fn a_symbol_inside_brackets_and_a_subscript_work() {
        let (ctx, mut editor) = focused("");
        type_text(&ctx, &mut editor, "(x : \\R) h\\0 ");
        assert_eq!(editor.text(), "(x : ℝ) h₀ ");
    }

    #[test]
    fn an_unknown_name_stays_as_typed() {
        let (ctx, mut editor) = focused("");
        type_text(&ctx, &mut editor, "\\nosuchname x");
        assert_eq!(editor.text(), "\\nosuchname x");
    }

    #[test]
    fn loading_replaces_the_text_and_the_version_moves() {
        let (ctx, mut editor) = focused("old");
        let before = editor.version();
        editor.load("new text\nsecond line\n");
        frame(&ctx, &mut editor, Skin::Dark, vec![]);
        assert_eq!(editor.text(), "new text\nsecond line\n");
        assert_ne!(editor.version(), before);
    }

    #[test]
    fn the_cursor_can_be_sent_to_a_place() {
        let (ctx, mut editor) = focused("first\nsecond ∧ third\n");
        editor.go_to(1, 9);
        frame(&ctx, &mut editor, Skin::Dark, vec![]);
        assert_eq!(editor.cursor(), (1, 9));
        type_text(&ctx, &mut editor, "X");
        assert_eq!(editor.text(), "first\nsecond ∧ Xthird\n");
    }

    #[test]
    fn leans_messages_become_marks() {
        let (_ctx, editor) = focused("theorem t : 1 = 2 := by\n  rfl\n");
        let message = |line, severity| lsp::Diagnostic {
            line,
            col: 2,
            end_line: line,
            end_col: 5,
            severity,
            message: "no".to_string(),
        };
        editor.set_marks(&[
            message(1, lsp::Severity::Error),
            message(0, lsp::Severity::Warning),
        ]);
        assert_eq!(editor.mark_count(), 2);
        editor.set_marks(&[]);
        assert_eq!(editor.mark_count(), 0);
    }

    #[test]
    fn the_editor_wears_each_skin_and_stays_readable() {
        for skin in Skin::ALL {
            let pal = palette(skin);
            let tokens = editor_tokens(skin);
            assert!(
                tokens.resolved().problems().is_empty(),
                "{skin:?}: {:?}",
                tokens.resolved().problems()
            );
            let ctx = ctx_for(skin);
            let scoped = ScopedTheme::new(&ctx, tokens);
            let t = scoped.within(&ctx, || EditorTokens::of(&ctx));
            assert_eq!(t.background, pal.panel, "{skin:?} background");
            assert_eq!(t.gutter, pal.panel, "{skin:?} gutter");
            assert_eq!(t.cursor, pal.text, "{skin:?} cursor");
            assert_eq!(t.error, pal.fail, "{skin:?} error");
            for (kind, color) in Kind::ALL.iter().zip(t.syntax) {
                let ratio = contrast(color, t.background);
                assert!(
                    ratio >= 4.5,
                    "{skin:?}: {kind:?} has contrast {ratio:.1} on the editor's background"
                );
                assert_ne!(color, pal.pass, "{skin:?}: {kind:?} is green");
            }
            assert!(
                contrast(t.line_number, t.background) >= 4.5,
                "{skin:?} line numbers"
            );
            // Selected and current lines must not swallow the text either.
            assert!(contrast(pal.text, t.selection) >= 4.5, "{skin:?} selection");
            assert!(
                contrast(pal.text, t.current_line) >= 7.0,
                "{skin:?} current line"
            );
        }
    }

    #[test]
    fn showing_the_editor_leaves_the_rest_of_the_app_as_it_was() {
        for skin in Skin::ALL {
            let ctx = ctx_for(skin);
            let before = ctx.global_style().visuals.clone();
            let mut editor = LeanEditor::new("theorem t : True := trivial\n");
            for _ in 0..3 {
                frame(&ctx, &mut editor, skin, vec![]);
            }
            let after = ctx.global_style().visuals.clone();
            assert_eq!(before.panel_fill, after.panel_fill, "{skin:?}");
            assert_eq!(
                before.override_text_color, after.override_text_color,
                "{skin:?}"
            );
            assert_eq!(before.dark_mode, after.dark_mode, "{skin:?}");
            assert_eq!(
                before.widgets.inactive.bg_fill,
                after.widgets.inactive.bg_fill
            );
        }
    }

    #[test]
    fn changing_the_skin_changes_the_editor() {
        let ctx = ctx_for(Skin::Dark);
        let mut editor = LeanEditor::new("x");
        frame(&ctx, &mut editor, Skin::Dark, vec![]);
        let dark = editor.theme.as_ref().map(|(s, _)| *s);
        frame(&ctx, &mut editor, Skin::Light, vec![]);
        let light = editor.theme.as_ref().map(|(s, _)| *s);
        assert_eq!(dark, Some(Skin::Dark));
        assert_eq!(light, Some(Skin::Light));
    }

    fn kinds(h: &mut LeanHighlighter, buffer: &Buffer, line: usize) -> Vec<Kind> {
        let got = h.highlight(buffer, line..line + 1, 500);
        got[0]
            .as_ref()
            .map(|runs| runs.iter().map(|r| r.kind).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_comment_opened_far_above_still_colours_a_line_asked_for_first() {
        let buffer = Buffer::from_text("/- open\nstill comment\n-/ def a := 1\n");
        let mut h = LeanHighlighter::default();
        assert_eq!(kinds(&mut h, &buffer, 1), vec![Kind::Comment]);
        assert_eq!(kinds(&mut h, &buffer, 2)[0], Kind::Comment);
        assert!(kinds(&mut h, &buffer, 2).contains(&Kind::Keyword));
    }

    #[test]
    fn closing_a_comment_above_recolours_the_lines_below() {
        let mut h = LeanHighlighter::default();
        let open = Buffer::from_text("/- open\ndef a := 1\n");
        assert_eq!(kinds(&mut h, &open, 1), vec![Kind::Comment]);
        let closed = Buffer::from_text("/- open -/\ndef a := 1\n");
        h.edited(0);
        assert!(kinds(&mut h, &closed, 1).contains(&Kind::Keyword));
    }

    #[test]
    fn a_line_too_far_for_the_budget_waits_and_comes_later() {
        let text: String = (0..50).map(|i| format!("def a{i} := {i}\n")).collect();
        let buffer = Buffer::from_text(&text);
        let mut h = LeanHighlighter::default();
        assert!(h.highlight(&buffer, 40..41, 10)[0].is_none());
        assert!(!h.ready(40));
        let mut passes = 0;
        while h.highlight(&buffer, 40..41, 10)[0].is_none() {
            passes += 1;
            assert!(passes < 10, "never got there");
        }
        assert!(h.ready(40));
    }

    #[test]
    fn asking_past_the_end_does_not_break() {
        let buffer = Buffer::from_text("def a := 1");
        let mut h = LeanHighlighter::default();
        let got = h.highlight(&buffer, 0..5, 500);
        assert_eq!(got.len(), 5);
        assert!(got[0].is_some());
        assert!(got[4].is_none());
    }

    #[test]
    fn with_the_systems_fonts_every_symbol_can_be_drawn() {
        let ctx = ctx_for(Skin::Dark);
        if crate::theme::install_symbol_fonts(&ctx) == 0 {
            // A system without any of the known fonts: nothing to check here.
            return;
        }
        let mut editor = LeanEditor::new("x");
        frame(&ctx, &mut editor, Skin::Dark, vec![]);
        let mut wanted: String = symbols::TABLE.iter().map(|(_, s)| *s).collect();
        wanted.push_str(crate::editor_tab::STARTER);
        wanted.push('\u{22a2}');
        for family in [egui::FontFamily::Monospace, egui::FontFamily::Proportional] {
            let id = egui::FontId::new(14.0, family.clone());
            let mut missing = String::new();
            for c in wanted.chars().filter(|c| !c.is_whitespace()) {
                if !ctx.fonts_mut(|f| f.has_glyph(&id, c)) && !missing.contains(c) {
                    missing.push(c);
                }
            }
            assert!(missing.is_empty(), "{family:?} cannot draw: {missing}");
        }
    }

    /// A measurement, not a pass or fail on a busy machine:
    /// cargo test -p proofcraft-app typing_into_a_long_file -- --ignored --nocapture.
    #[test]
    #[ignore = "measures time"]
    fn typing_into_a_long_file_stays_fast() {
        let text: String = (0..2000)
            .map(|i| format!("theorem t{i} (a b : Nat) (h : a = b) : a + {i} = b + {i} := by rw [h] -- step\n"))
            .collect();
        let (ctx, mut editor) = focused(&text);
        editor.go_to(1000, 5);
        frame(&ctx, &mut editor, Skin::Dark, vec![]);
        let mut worst = std::time::Duration::ZERO;
        for c in "hello world, this is typing".chars() {
            let start = std::time::Instant::now();
            frame(
                &ctx,
                &mut editor,
                Skin::Dark,
                vec![egui::Event::Text(c.to_string())],
            );
            worst = worst.max(start.elapsed());
        }
        println!("MEASURED worst frame while typing into 2000 lines: {worst:?}");
        assert!(editor.text().contains("hello world, this is typing"));
        assert!(worst < std::time::Duration::from_millis(250), "{worst:?}");
    }

    #[test]
    fn sorry_is_coloured_as_a_fault() {
        let buffer = Buffer::from_text("theorem t : 1 = 2 := by\n  sorry\n");
        let mut h = LeanHighlighter::default();
        assert!(kinds(&mut h, &buffer, 1).contains(&Kind::Invalid));
    }
}
