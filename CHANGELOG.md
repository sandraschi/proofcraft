# Changelog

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
