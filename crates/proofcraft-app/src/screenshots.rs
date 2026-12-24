//! Pictures of the app drawn without a window, so that an agent (or CI) can look at
//! what a change did to the screen. Not run by default:
//!
//! `cargo test -p proofcraft-app screenshots -- --ignored --nocapture`
//!
//! If no picture can be made ("Failed to create render state", seen on Windows when the
//! test is started from a service), pick the graphics card: `set WGPU_BACKEND=vulkan`.
//!
//! The PNG files go to the folder named in `PROOFCRAFT_SHOTS`, or to
//! `proofcraft-shots` in the system's temporary folder.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use crate::editor_tab::{EditorTab, STARTER};
use crate::theme::{apply_skin, install_symbol_fonts, palette, Skin, UiPrefs};
use eframe::egui;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn shots_dir() -> PathBuf {
    let dir = std::env::var_os("PROOFCRAFT_SHOTS").map_or_else(
        || std::env::temp_dir().join("proofcraft-shots"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).expect("folder for the pictures");
    dir
}

#[test]
#[ignore = "draws pictures; needs a graphics adapter"]
fn screenshots_of_the_lean_editor() {
    let data = std::env::temp_dir().join(format!("pc-shots-data-{}", std::process::id()));
    for skin in Skin::ALL {
        let _ = std::fs::remove_dir_all(&data);
        let pal = palette(skin);
        let mut tab = EditorTab::new(data.clone());
        let text = format!(
            "{STARTER}\n-- An error, to see how it is marked:\ntheorem wrong (n : Nat) : n + 1 = n := by\n  rfl\n"
        );
        tab.load_for_picture(&text, 3, 4);
        let mut fonts_done = false;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1320.0, 840.0))
            .wgpu()
            .build_ui(move |ui| {
                if !fonts_done {
                    install_symbol_fonts(ui.ctx());
                    apply_skin(
                        ui.ctx(),
                        &UiPrefs {
                            skin,
                            zoom_factor: 1.0,
                            show_tab_bar: true,
                        },
                    );
                    fonts_done = true;
                }
                egui::CentralPanel::default().show(ui, |ui| tab.ui(ui, skin, &pal));
            });
        // Give Lean time to answer; the picture should show goals and messages.
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(25) {
            harness.step();
            std::thread::sleep(Duration::from_millis(50));
        }
        let image = harness.render().expect("picture");
        let path = shots_dir().join(format!("editor-{skin:?}.png"));
        image.save(&path).expect("save the picture");
        println!("SHOT {}", path.display());
    }
    let _ = std::fs::remove_dir_all(&data);
}
