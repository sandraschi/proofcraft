# Changelog

## Unreleased
### Fixed
- With a saved zoom other than 100% the first frame was laid out for a window of up to 13333 points in both directions. In a related app this ended the program at every start. The zoom is now set once the window has a size.

## 0.3.0 - 2026-12-31

- New: Lean Editor tab. Open, edit and save a Lean file, with the goal at the cursor and messages from Lean as you type. The editor does not audit proofs yet and says so.
- Fixed: a Lean check was reported as rejected when Lean could not read its own library on a very busy computer. It is repeated now, and otherwise the result says so.
- Fixed: number-system letters and some arrows showed as empty boxes.
- Fixed: The text is readable whether Windows uses light or dark mode. Before, headings could be pale on white.
- Fixed: The programs start on a Windows without the Visual C++ runtime. Before, they needed `VCRUNTIME140.dll` and did not start on a fresh Windows.
- Fixed: No black console window beside the app.

### Added
- Lean Editor tab (steps 1 and 2 of [docs/EDITOR_DESIGN.md](docs/EDITOR_DESIGN.md)): open, edit and save a Lean file; the goal at the cursor and Lean's messages while typing; error marks in the text; symbol input (`\and` plus space); colouring for Lean; a draft copy so unsaved text survives a crash. A file with commands that run code (`#eval`) is not given to Lean without permission.
- The editor does not audit yet. Its status line says "not audited", and nothing in the tab says "proved".
- System symbol fonts are added behind egui's own, so the number-system letters and some arrows no longer show as empty boxes anywhere in the app.

### Added (for development)
- `cargo test -p proofcraft-app screenshots -- --ignored` draws the Lean Editor without a window in all three skins and saves PNG files, so a change to the screen can be looked at.

### Fixed
- A Lean check was reported as `rejected` when Lean could not read one of its own library files, which happens on a very busy computer and says nothing about the proof. The run is now repeated up to twice; if that does not help, the result says so.

### Changed
- The About window shows the real version.

### Dependencies
- `egui-pop-editors` 0.24.0 and `egui-pop-core` 0.22.0 (MIT OR Apache-2.0, pinned exactly, used by one file) for the editor widget; `rfd` for the file dialogs.

## 0.2.1 - 2026-12-22
### Fixed
- Lean checks accepted proofs from invented axioms (including `1 = 2`), theorems that only state `True`, empty files, and ran `#eval` code on the host. Every check now goes through an acceptance audit ported from leanforge-mcp.
- "DOES NOT PASS" from a verifier counted as a pass. Only a bare `PASS` line counts now.
- Verifiers now see the problem statement, not just the draft.
- `sorry` in a block comment no longer rejects a valid proof.
- Lean is run from a pinned toolchain (v4.36.0) instead of elan's `stable`, which could start a silent download, and is stopped after 5 minutes. At most four checks run at once.
- CI installs Lean, so the Lean tests run there.

### Changed
- Problem status `Verified` is now `LLM-Reviewed`, because that is what it was. Existing databases are read correctly.
- "Lean verified" flags set by v0.2.0 on your own lemmas are cleared once. The Lean code is kept; formalize again to re-check.
- `check-lean` and `proof_check_lean` use the configured Lake project, take an optional `statement`, and report the theorems and axioms found.

### Docs
- Folded in the planned mathcraft app: `docs/ROADMAP.md`, `docs/HARDWARE.md`, `docs/CHRONICLE.md`. README lists the acceptance audit and hardware profiles as Planned.

## 0.2.0 - 2026-11-26
- Added 4-column Kanban pipeline board with `PAPER DEMO` vs `LOCAL` honesty badges.
- Added animated 8-stage Cogentic + Lean 4 loop visualizer and round telemetry chart.
- Added online problem importer (`arXiv`, `erdosproblems.com`, `.lean`), curated problem packs, and standalone Lake project export (`lakefile.toml` + `VerifiedLemmas.lean`).
- Added modular `docs/` stack, 4-panel usage cartoon, and 7-tab Help Center (57 passing tests).

## 0.1.1 - 2026-11-26
- Added Grounded Literature Reviewer (`literature.rs`, arXiv Atom fetch + SQLite persistence + prover briefing injection).
- Added optional Lean 4 subprocess sub-lemma check (`lean.rs`, `proof_check_lean`, Ledger panel).
- Added `std::thread::scope` parallel prover dispatch for API providers.
- Added collapsible Proof Copilot right dock in `proofcraft-app` and topped up workspace tests above Tier 1 floor (>= 20 tests).

## 0.1.0 - 2026-11-26
- Initial greenfield Pure-Rust ArtCraft scaffold (`proofcraft-core`, `proofcraft-mcp`, `proofcraft-app`) authorized by Sandra.
- Implemented Cogentic-inspired prove-verify-ledger engine, SQLite persistence, embedded `seed/demo_data.json`, live LLM discovery/routing, hard budget caps, MCP `2026-07-28` stdio server, and 3-skin `egui` studio with 7-tab Help Center and Settings.
