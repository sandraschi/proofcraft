#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod editor_tab;
mod editor_widget;
#[cfg(test)]
mod screenshots;
mod theme;
mod views;

use eframe::egui::{self, Key, RichText};
use proofcraft_core::help::HelpTab;
use proofcraft_core::model::{
    BudgetConfig, DiscoveryResult, ProblemDetail, ProviderConfig, RoleRouting, RoundReport,
};
use proofcraft_core::store::ProofStore;
use proofcraft_core::{dispatch, Command};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use theme::{apply_skin, load_prefs, palette, save_prefs, Skin, UiPrefs};
use views::{
    render_advisor, render_help, render_kanban, render_ledger, render_manuscript, render_rounds,
    render_settings, render_workspace, MainTab, SettingsSection,
};

fn default_db_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local)
            .join("proofcraft")
            .join("proofcraft.sqlite")
    } else {
        PathBuf::from("proofcraft.sqlite")
    }
}

/// The app's own folder, next to its database.
fn data_dir() -> PathBuf {
    default_db_path()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn run_smoke_test() -> i32 {
    let Ok(store) = ProofStore::open_in_memory() else {
        eprintln!("smoke-test failed: could not open in-memory store");
        return 1;
    };
    let Ok(loaded) = store.load_embedded_seed() else {
        eprintln!("smoke-test failed: could not load embedded seed");
        return 1;
    };
    if loaded < 2 {
        eprintln!("smoke-test failed: expected >= 2 demo problems, got {loaded}");
        return 1;
    }
    let Ok(problems) = store.list_problems() else {
        eprintln!("smoke-test failed: list_problems failed");
        return 1;
    };
    let Ok(detail) = store.get_problem_detail(&problems[0].id) else {
        eprintln!("smoke-test failed: get_problem_detail failed");
        return 1;
    };
    if detail.ledger.is_empty() || detail.attempts.is_empty() {
        eprintln!("smoke-test failed: seed detail missing ledger or attempts");
        return 1;
    }
    println!(
        "proofcraft-app smoke-test OK ({} problems, {} ledger entries in first problem)",
        problems.len(),
        detail.ledger.len()
    );
    0
}

fn install_crash_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("proofcraft-app panic: {info}\n");
        eprintln!("{msg}");
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let dir = PathBuf::from(local).join("proofcraft");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("crash.log"), &msg);
        }
    }));
}

fn main() {
    install_crash_hook();
    if std::env::args().any(|a| a == "--smoke-test") {
        std::process::exit(run_smoke_test());
    }

    let db_path = default_db_path();
    let store = match ProofStore::open(&db_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to open proofcraft database: {e}");
            std::process::exit(1);
        }
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1320.0, 840.0])
            .with_min_inner_size([920.0, 600.0])
            .with_title("proofcraft - Cogentic Automated Proof Discovery Studio"),
        ..Default::default()
    };

    let res = eframe::run_native(
        "proofcraft",
        options,
        Box::new(|cc| {
            let prefs = load_prefs();
            theme::install_symbol_fonts(&cc.egui_ctx);
            // Colours now, the saved zoom in the first `ui` call: set before the window has a
            // size, it would scale egui's 10000 point placeholder window, and the first frame
            // would be huge (BUG-149).
            let unzoomed = UiPrefs {
                zoom_factor: 1.0,
                ..prefs.clone()
            };
            apply_skin(&cc.egui_ctx, &unzoomed);
            Ok(Box::new(ProofCraftApp::new(store, prefs)))
        }),
    );

    if let Err(e) = res {
        eprintln!("eframe error: {e}");
        std::process::exit(1);
    }
}

struct ProofCraftApp {
    store: ProofStore,
    prefs: UiPrefs,
    active_tab: MainTab,
    help_tab: HelpTab,
    settings_section: SettingsSection,
    selected_problem_id: String,
    provider: ProviderConfig,
    routing: RoleRouting,
    budget: BudgetConfig,
    discovery: Option<DiscoveryResult>,
    status_msg: String,
    export_tex: bool,
    new_prob_title: String,
    new_prob_domain: String,
    new_prob_stmt: String,
    new_prob_budget: u32,
    new_dir_name: String,
    new_dir_claim: String,
    new_arxiv_id: String,
    import_url: String,
    anim_playing: bool,
    lean_code: String,
    lean_output: String,
    lean_label: String,
    show_copilot: bool,
    copilot_input: String,
    copilot_messages: Vec<(String, String)>,
    provers_per_round: u32,
    show_palette: bool,
    palette_query: String,
    show_shortcuts: bool,
    show_about: bool,
    round_rx: Option<Receiver<std::result::Result<RoundReport, String>>>,
    round_running: bool,
    /// Made when the Lean Editor tab is first shown: that is when Lean is started.
    editor_tab: Option<editor_tab::EditorTab>,
    /// The saved zoom waits for the first `ui` call, when the window has a size.
    zoom_pending: bool,
}

impl ProofCraftApp {
    fn new(store: ProofStore, prefs: UiPrefs) -> Self {
        let selected_problem_id = store
            .list_problems()
            .ok()
            .and_then(|v| v.first().map(|p| p.id.clone()))
            .unwrap_or_default();

        let lean_st = proofcraft_core::lean::lean_status();
        let lean_label = if lean_st.available {
            let short = lean_st.version.split(',').next().unwrap_or("Lean 4").trim();
            short.to_string()
        } else {
            "Lean: not found".to_string()
        };

        Self {
            store,
            prefs,
            active_tab: MainTab::Workspace,
            help_tab: HelpTab::GetStarted,
            settings_section: SettingsSection::Appearance,
            selected_problem_id,
            provider: ProviderConfig::default(),
            routing: RoleRouting::default(),
            budget: BudgetConfig::default(),
            discovery: None,
            status_msg: "Ready. Select a problem or configure LLM discovery in Settings (Ctrl+,)."
                .to_string(),
            export_tex: false,
            new_prob_title: String::new(),
            new_prob_domain: "Theoretical Computer Science".to_string(),
            new_prob_stmt: String::new(),
            new_prob_budget: 200,
            new_dir_name: String::new(),
            new_dir_claim: String::new(),
            new_arxiv_id: String::new(),
            import_url: String::new(),
            anim_playing: false,
            lean_code: "theorem sanity : 1 + 1 = 2 := rfl".to_string(),
            lean_output: String::new(),
            lean_label,
            show_copilot: false,
            copilot_input: String::new(),
            copilot_messages: Vec::new(),
            provers_per_round: 2,
            show_palette: false,
            palette_query: String::new(),
            show_shortcuts: false,
            show_about: false,
            round_rx: None,
            round_running: false,
            editor_tab: None,
            zoom_pending: true,
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let mut prefs_changed = false;
        ctx.input(|i| {
            if i.modifiers.ctrl && i.smooth_scroll_delta.y.abs() > 0.1 {
                let delta = if i.smooth_scroll_delta.y > 0.0 {
                    0.05
                } else {
                    -0.05
                };
                self.prefs.zoom_factor = (self.prefs.zoom_factor + delta).clamp(0.75, 2.0);
                prefs_changed = true;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::B) {
                self.prefs.show_tab_bar = !self.prefs.show_tab_bar;
                prefs_changed = true;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::K) {
                self.show_palette = !self.show_palette;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::Comma) {
                self.active_tab = MainTab::Settings;
            }
        });
        if prefs_changed {
            apply_skin(ctx, &self.prefs);
            save_prefs(&self.prefs);
        }
    }

    fn trigger_round(&mut self) {
        if self.round_running || self.selected_problem_id.is_empty() {
            return;
        }
        let pid = self.selected_problem_id.clone();
        let provers = self.provers_per_round;
        let provider = self.provider.clone();
        let routing = self.routing.clone();
        let budget = self.budget.clone();
        let db_path = default_db_path();
        let (tx, rx) = mpsc::channel();
        self.round_rx = Some(rx);
        self.round_running = true;
        self.status_msg = format!("Running Cogentic round ({provers} provers) on {pid}...");

        std::thread::spawn(move || {
            let res = match ProofStore::open(&db_path) {
                Ok(s) => dispatch(
                    &s,
                    &provider,
                    &routing,
                    &budget,
                    Command::RunRound {
                        problem_id: pid,
                        provers,
                    },
                )
                .and_then(|v| serde_json::from_value::<RoundReport>(v).map_err(Into::into))
                .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(res);
        });
    }

    fn poll_background(&mut self) {
        if let Some(rx) = &self.round_rx {
            if let Ok(res) = rx.try_recv() {
                self.round_running = false;
                self.round_rx = None;
                match res {
                    Ok(report) => {
                        self.status_msg = format!(
                            "Round {} complete: {} calls, {} lemmas promoted, accepted by both LLM verifiers: {}",
                            report.round,
                            report.calls_spent,
                            report.lemmas_promoted,
                            report.llm_reviewed_solution
                        );
                    }
                    Err(err) => {
                        self.status_msg = format!("Round failed: {err}");
                    }
                }
            }
        }
    }
}

impl eframe::App for ProofCraftApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if std::mem::take(&mut self.zoom_pending) {
            apply_skin(&ctx, &self.prefs);
        }
        self.handle_shortcuts(&ctx);
        self.poll_background();
        let pal = palette(self.prefs.skin);

        egui::Panel::top("menu_bar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Export Markdown...").clicked() {
                        self.export_tex = false;
                        self.active_tab = MainTab::Manuscript;
                        ui.close();
                    }
                    if ui.button("Export LaTeX...").clicked() {
                        self.export_tex = true;
                        self.active_tab = MainTab::Manuscript;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.button("Preferences... (Ctrl+,)").clicked() {
                        self.active_tab = MainTab::Settings;
                        ui.close();
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui
                        .checkbox(&mut self.prefs.show_tab_bar, "Show Tab Bar (Ctrl+B)")
                        .changed()
                    {
                        save_prefs(&self.prefs);
                    }
                    ui.menu_button("Interface Theme", |ui| {
                        for s in Skin::ALL {
                            if ui.radio_value(&mut self.prefs.skin, s, s.label()).clicked() {
                                apply_skin(&ctx, &self.prefs);
                                save_prefs(&self.prefs);
                                ui.close();
                            }
                        }
                    });
                    if ui.button("Reset Zoom (100%)").clicked() {
                        self.prefs.zoom_factor = 1.0;
                        apply_skin(&ctx, &self.prefs);
                        save_prefs(&self.prefs);
                        ui.close();
                    }
                });
                ui.menu_button("Run", |ui| {
                    if ui.button("Run Proof Round").clicked() {
                        self.trigger_round();
                        ui.close();
                    }
                    if ui.button("View Rounds & Verifiers").clicked() {
                        self.active_tab = MainTab::Rounds;
                        ui.close();
                    }
                });
                ui.menu_button("Ledger", |ui| {
                    if ui.button("Verified Lemmas & Dead Ends").clicked() {
                        self.active_tab = MainTab::Ledger;
                        ui.close();
                    }
                    if ui.button("Process Advisor Log").clicked() {
                        self.active_tab = MainTab::Advisor;
                        ui.close();
                    }
                });
                ui.menu_button("Window", |ui| {
                    for tab in MainTab::ALL {
                        if ui.button(tab.label()).clicked() {
                            self.active_tab = tab;
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Command Palette... (Ctrl+K)").clicked() {
                        self.show_palette = true;
                        ui.close();
                    }
                    if ui.button("Keyboard Shortcuts...").clicked() {
                        self.show_shortcuts = true;
                        ui.close();
                    }
                    ui.separator();
                    for h in HelpTab::ALL {
                        if ui.button(h.title()).clicked() {
                            self.help_tab = h;
                            self.active_tab = MainTab::Help;
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("About proofcraft").clicked() {
                        self.show_about = true;
                        ui.close();
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(self.prefs.skin.label()).clicked() {
                        self.prefs.skin = match self.prefs.skin {
                            Skin::Dark => Skin::Light,
                            Skin::Light => Skin::IvoryProof,
                            Skin::IvoryProof => Skin::Dark,
                        };
                        apply_skin(&ctx, &self.prefs);
                        save_prefs(&self.prefs);
                    }
                    if ui.selectable_label(self.show_copilot, "Copilot").clicked() {
                        self.show_copilot = !self.show_copilot;
                    }
                });
            });

            if self.prefs.show_tab_bar {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    for tab in MainTab::ALL {
                        ui.selectable_value(&mut self.active_tab, tab, tab.label());
                    }
                });
            }
        });

        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.status_msg).color(pal.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} | Provider: {} | Zoom: {:.0}%",
                            self.lean_label,
                            self.provider.kind.as_str(),
                            self.prefs.zoom_factor * 100.0
                        ))
                        .color(pal.muted),
                    );
                });
            });
        });

        // The Lean Editor works on a file, not on a research problem, and needs the width.
        if self.active_tab != MainTab::Editor {
            egui::Panel::left("problems_sidebar")
                .default_size(270.0)
                .show(ui, |ui| {
                    ui.heading(RichText::new("Research Problems").color(pal.text));
                    ui.add_space(4.0);
                    let problems = self.store.list_problems().unwrap_or_default();
                    for p in &problems {
                        let selected = p.id == self.selected_problem_id;
                        let prefix = if p.is_demo { "DEMO " } else { "" };
                        if ui
                            .selectable_label(
                                selected,
                                format!("[{}{}] {}", prefix, p.status.as_str(), p.title),
                            )
                            .clicked()
                        {
                            self.selected_problem_id = p.id.clone();
                        }
                    }
                    if self.selected_problem_id.is_empty() {
                        if let Some(first) = problems.first() {
                            self.selected_problem_id = first.id.clone();
                        }
                    }

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Provers:");
                        ui.add(egui::DragValue::new(&mut self.provers_per_round).range(1..=8));
                    });
                    let btn_label = if self.round_running {
                        "Running Round..."
                    } else {
                        "Run Proof Round"
                    };
                    if ui
                        .add_enabled(
                            !self.round_running && !self.selected_problem_id.is_empty(),
                            egui::Button::new(btn_label),
                        )
                        .clicked()
                    {
                        self.trigger_round();
                    }

                    ui.separator();
                    ui.collapsing("New Problem", |ui| {
                        ui.label("Title:");
                        ui.text_edit_singleline(&mut self.new_prob_title);
                        ui.label("Domain:");
                        ui.text_edit_singleline(&mut self.new_prob_domain);
                        ui.label("Statement:");
                        ui.text_edit_multiline(&mut self.new_prob_stmt);
                        ui.add(
                            egui::DragValue::new(&mut self.new_prob_budget)
                                .range(10..=2000)
                                .prefix("Max Calls: "),
                        );
                        if ui.button("Create Problem").clicked() {
                            match self.store.create_problem(
                                &self.new_prob_title,
                                &self.new_prob_domain,
                                &self.new_prob_stmt,
                                self.new_prob_budget,
                            ) {
                                Ok(p) => {
                                    self.selected_problem_id = p.id;
                                    self.new_prob_title.clear();
                                    self.new_prob_stmt.clear();
                                    self.status_msg = "Created new problem.".to_string();
                                }
                                Err(e) => self.status_msg = format!("Error: {e}"),
                            }
                        }
                    });
                });
        }

        if self.show_copilot {
            egui::Panel::right("proof_copilot")
                .default_size(320.0)
                .show(ui, |ui| {
                    ui.heading(RichText::new("Proof Copilot").color(pal.text));
                    let model_label = if self.provider.default_model.is_empty() {
                        "No model discovered"
                    } else {
                        &self.provider.default_model
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} | {}",
                            self.provider.kind.as_str(),
                            model_label
                        ))
                        .small()
                        .color(pal.accent),
                    );
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height((ui.available_height() - 90.0).max(60.0))
                        .show(ui, |ui| {
                            for (role, text) in &self.copilot_messages {
                                ui.label(RichText::new(role).strong().color(pal.accent));
                                ui.label(RichText::new(text).color(pal.text));
                                ui.add_space(6.0);
                            }
                        });
                    ui.separator();
                    ui.text_edit_multiline(&mut self.copilot_input);
                    ui.horizontal(|ui| {
                        if ui.button("Ask Copilot").clicked() && !self.copilot_input.trim().is_empty()
                        {
                            let prompt = self.copilot_input.trim().to_string();
                            self.copilot_messages.push(("You".to_string(), prompt.clone()));
                            self.copilot_input.clear();
                            let sys = "You are the proofcraft mathematical copilot. Be rigorous and concise.";
                            match proofcraft_core::llm::complete(&self.provider, "", sys, &prompt) {
                                Ok(ans) => self.copilot_messages.push(("Copilot".to_string(), ans)),
                                Err(e) => self
                                    .copilot_messages
                                    .push(("Error (configure in Settings)".to_string(), e.to_string())),
                            }
                        }
                        if ui.button("Clear").clicked() {
                            self.copilot_messages.clear();
                        }
                    });
                });
        }

        egui::CentralPanel::default().show(ui, |ui| {
            let detail: Option<ProblemDetail> = if self.selected_problem_id.is_empty() {
                None
            } else {
                self.store.get_problem_detail(&self.selected_problem_id).ok()
            };

            match self.active_tab {
                MainTab::Kanban => render_kanban(
                    ui,
                    &pal,
                    &self.store,
                    &mut self.selected_problem_id,
                    &mut self.active_tab,
                    self.round_running,
                    &mut self.import_url,
                    &mut self.status_msg,
                ),
                MainTab::Help => render_help(ui, &pal, &mut self.help_tab),
                MainTab::Editor => {
                    let tab = self
                        .editor_tab
                        .get_or_insert_with(|| editor_tab::EditorTab::new(data_dir()));
                    tab.ui(ui, self.prefs.skin, &pal);
                }
                MainTab::Settings => render_settings(
                    ui,
                    &pal,
                    &mut self.settings_section,
                    &mut self.prefs,
                    &mut self.provider,
                    &mut self.routing,
                    &mut self.budget,
                    &mut self.discovery,
                    &self.store,
                    &mut self.status_msg,
                ),
                _ => {
                    let Some(d) = detail else {
                        ui.label("No problem selected. Create one in the sidebar or reload Demo Data in Settings.");
                        return;
                    };
                    match self.active_tab {
                        MainTab::Workspace => render_workspace(
                            ui,
                            &pal,
                            &d,
                            &mut self.new_dir_name,
                            &mut self.new_dir_claim,
                            &mut self.new_arxiv_id,
                            &self.store,
                            &mut self.status_msg,
                        ),
                        MainTab::Rounds => render_rounds(
                            ui,
                            &pal,
                            &d,
                            self.round_running,
                            &mut self.anim_playing,
                        ),
                        MainTab::Ledger => render_ledger(
                            ui,
                            &pal,
                            &d,
                            &mut self.lean_code,
                            &mut self.lean_output,
                            &self.store,
                            &self.provider,
                            &self.routing,
                            &self.budget,
                            &mut self.status_msg,
                        ),
                        MainTab::Advisor => render_advisor(ui, &pal, &d),
                        MainTab::Manuscript => render_manuscript(
                            ui,
                            &pal,
                            &self.store,
                            &d.problem.id,
                            &mut self.export_tex,
                            &mut self.status_msg,
                        ),
                        MainTab::Kanban
                        | MainTab::Help
                        | MainTab::Settings
                        | MainTab::Editor => {}
                    }
                }
            }
        });

        if self.show_palette {
            egui::Window::new("Command Palette (Ctrl+K)")
                .collapsible(false)
                .open(&mut self.show_palette)
                .show(&ctx, |ui| {
                    ui.text_edit_singleline(&mut self.palette_query);
                    let q = self.palette_query.to_ascii_lowercase();
                    for tab in MainTab::ALL {
                        if (q.is_empty() || tab.label().to_ascii_lowercase().contains(&q))
                            && ui.button(format!("Go to: {}", tab.label())).clicked()
                        {
                            self.active_tab = tab;
                        }
                    }
                });
        }

        if self.show_shortcuts {
            egui::Window::new("Keyboard Shortcuts")
                .collapsible(false)
                .open(&mut self.show_shortcuts)
                .show(&ctx, |ui| {
                    ui.label("Ctrl + Mouse Wheel : Zoom UI");
                    ui.label("Ctrl + B : Show/Hide Tab Bar");
                    ui.label("Ctrl + K : Command Palette");
                    ui.label("Ctrl + , : Settings");
                    ui.separator();
                    ui.label("In the Lean Editor:");
                    ui.label("Ctrl + S : Save    Ctrl + O : Open    Ctrl + Z / Ctrl + Y : Undo / Redo");
                    ui.label("Ctrl + F : Find    \\and + Space : the symbol for 'and', likewise \\to, \\R, \\le");
                });
        }

        if self.show_about {
            egui::Window::new("About proofcraft")
                .collapsible(false)
                .open(&mut self.show_about)
                .show(&ctx, |ui| {
                    ui.heading(concat!("proofcraft v", env!("CARGO_PKG_VERSION")));
                    ui.label("Cogentic-inspired multi-agent automated proof discovery studio.");
                    ui.label("Pure Rust (L1 core + L2 CLI/MCP + L3 egui).");
                    ui.label("License: MIT OR Apache-2.0");
                });
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn all_skins_have_distinct_high_contrast_palettes() {
        for skin in Skin::ALL {
            let p = palette(skin);
            assert_ne!(p.bg, p.text);
            assert_ne!(p.card, p.text);
            assert!(!skin.label().is_empty());
        }
    }

    #[test]
    fn ui_prefs_defaults_and_roundtrip_json() {
        let prefs = UiPrefs::default();
        assert_eq!(prefs.zoom_factor, 1.0);
        assert!(prefs.show_tab_bar);
        let raw = serde_json::to_string(&prefs).expect("serialize");
        let back: UiPrefs = serde_json::from_str(&raw).expect("deserialize");
        assert_eq!(back.skin, prefs.skin);
    }

    #[test]
    fn smoke_test_passes_on_embedded_seed() {
        assert_eq!(run_smoke_test(), 0);
    }

    #[test]
    fn all_main_tabs_have_non_empty_labels() {
        assert_eq!(MainTab::ALL.len(), 9);
        for tab in MainTab::ALL {
            assert!(!tab.label().is_empty());
        }
    }

    #[test]
    fn the_lean_editor_sits_between_the_ledger_and_the_advisor() {
        let at = |tab| {
            MainTab::ALL
                .iter()
                .position(|t| *t == tab)
                .expect("in the list")
        };
        assert_eq!(at(MainTab::Editor), at(MainTab::Ledger) + 1);
        assert_eq!(at(MainTab::Advisor), at(MainTab::Editor) + 1);
        assert_eq!(MainTab::Editor.label(), "Lean Editor");
    }

    #[test]
    fn the_apps_folder_is_never_an_empty_path() {
        assert!(!data_dir().as_os_str().is_empty());
    }

    #[test]
    fn dark_and_light_skins_use_expected_polarity() {
        let dark = palette(Skin::Dark);
        let light = palette(Skin::Light);
        let ivory = palette(Skin::IvoryProof);
        assert!(dark.bg.r() < 40);
        assert!(light.bg.r() > 200);
        assert!(ivory.bg.r() > 200);
    }

    #[test]
    fn headless_egui_renders_all_tabs_and_skins_without_panic() {
        let store = ProofStore::open_in_memory().expect("db");
        store.load_embedded_seed().expect("seed");
        let detail = store
            .get_problem_detail("prob-anytime-experts")
            .expect("detail");
        let provider = ProviderConfig::default();
        let routing = RoleRouting::default();
        let budget = BudgetConfig::default();

        for skin in Skin::ALL {
            let prefs = UiPrefs {
                skin,
                zoom_factor: 1.0,
                show_tab_bar: true,
            };
            let ctx = egui::Context::default();
            apply_skin(&ctx, &prefs);
            let pal = palette(skin);
            let mut dir_name = String::new();
            let mut dir_claim = String::new();
            let mut arxiv_id = String::new();
            let mut lean_code = "theorem x : 1 = 1 := rfl".to_string();
            let mut lean_out = String::new();
            let mut status_msg = String::new();
            let mut export_tex = false;
            let mut help_tab = HelpTab::GetStarted;
            let mut settings_sec = SettingsSection::Appearance;
            let mut prefs_mut = prefs.clone();
            let mut prov_mut = provider.clone();
            let mut rout_mut = routing.clone();
            let mut bud_mut = budget.clone();
            let mut disc = None;

            let mut sel_pid = detail.problem.id.clone();
            let mut active_tab = MainTab::Kanban;
            let mut import_url = String::new();
            let mut anim_playing = true;

            let mut full_output = ctx.run_ui(egui::RawInput::default(), |ui| {
                render_kanban(
                    ui,
                    &pal,
                    &store,
                    &mut sel_pid,
                    &mut active_tab,
                    false,
                    &mut import_url,
                    &mut status_msg,
                );
                render_workspace(
                    ui,
                    &pal,
                    &detail,
                    &mut dir_name,
                    &mut dir_claim,
                    &mut arxiv_id,
                    &store,
                    &mut status_msg,
                );
                render_rounds(ui, &pal, &detail, false, &mut anim_playing);
                render_ledger(
                    ui,
                    &pal,
                    &detail,
                    &mut lean_code,
                    &mut lean_out,
                    &store,
                    &prov_mut,
                    &rout_mut,
                    &bud_mut,
                    &mut status_msg,
                );
                render_advisor(ui, &pal, &detail);
                render_manuscript(
                    ui,
                    &pal,
                    &store,
                    &detail.problem.id,
                    &mut export_tex,
                    &mut status_msg,
                );
                render_help(ui, &pal, &mut help_tab);
                render_settings(
                    ui,
                    &pal,
                    &mut settings_sec,
                    &mut prefs_mut,
                    &mut prov_mut,
                    &mut rout_mut,
                    &mut bud_mut,
                    &mut disc,
                    &store,
                    &mut status_msg,
                );
            });
            full_output.textures_delta.clear();
        }
    }

    #[test]
    fn ui_source_has_no_em_dash_or_tofu_glyphs() {
        let sources = [
            include_str!("main.rs"),
            include_str!("views.rs"),
            include_str!("theme.rs"),
            include_str!("editor_tab.rs"),
            include_str!("editor_widget.rs"),
        ];
        for src in sources {
            assert!(!src.contains('\u{2014}'), "em dash found in UI source");
            assert!(!src.contains('\u{25A1}'), "tofu glyph found in UI source");
            assert!(
                !src.contains('\u{FFFD}'),
                "replacement char found in UI source"
            );
        }
    }
}
