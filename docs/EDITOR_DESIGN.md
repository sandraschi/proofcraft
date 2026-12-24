# Lean editor with live goals: design

Status: **draft, waiting for Sandra's approval** (2026-12-24). Nothing is built yet.

## Why

The AI provers in proofcraft often get close and stop: one obsolete step, one
missing lemma. Today the only way to finish such a proof is to copy it into another
program. The editor lets you open what a prover wrote, see what is left to prove at
the cursor, fix it, and have the result checked by the same audit as everything else.

Decided by Sandra: build it, plan first; use the ready-made editor widget; Lean
connection and live-goal tab first; main purpose is finishing what the AI provers
write.

## Goals

- Open, edit and save `.lean` files, and lemmas from the ledger.
- Show the goal at the cursor while typing, and errors where they are.
- Never call something proved because the editor shows no errors. Only the audit does.
- Work without Mathlib, and with any Lake project the user points to.

## Not goals

- Replacing VS Code. No git, terminal, plugins, remote projects or debugger.
- Competing with Lean Studio (native Lean IDE for Windows, macOS and Linux, MIT) as a
  general Lean IDE. proofcraft's own point is the link to its provers and its audit.
- Interactive widgets in the goal view (pictures, click to insert). Goals are text.

This has failed if the editor feels slower than typing, loses text, or shows a green
sign for something the audit would reject.

## What you see

A new tab, "Editor", between Verified Ledger and Process Advisor.

```
[Open] [Save] [Check]   nesbitt.lean *        Lean 4.35, my-project
+---------------------------------------+---------------------------+
| 1  import Mathlib                     | Goal here                 |
| 2                                     |   a b c : R               |
| 3  theorem nesbitt ... := by          |   ha : 0 < a              |
| 4    field_simp                       |   |- 3 * (b + c) * ...    |
| 5 x  rw [div_le_div_iff ...]          +---------------------------+
| 6    nlinarith [...]                  | Messages                  |
|                                       |   5: rewrite failed: ...  |
+---------------------------------------+---------------------------+
| Lean is checking: 40 %          1 error            not audited    |
+-------------------------------------------------------------------+
```

- The goal follows the cursor. While Lean is behind, the old goal stays, greyed and
  marked "updating".
- `\and` plus space becomes `∧`, `\R` becomes `ℝ`, and so on.
- The bottom right says "not audited", "audit passed" or "audit failed". Any edit sets
  it back to "not audited". No green anywhere else.
- Unsaved text survives a crash (draft copy in the app's data folder).

## Safety: Lean runs code

A Lean server executes `#eval` and similar commands in any file it is given, as soon as
the file is open. The 0.2.1 audit blocks this for checks; the editor must not reopen
the hole.

- Before any text goes to the server, the lexical guard from `audit.rs` looks for
  commands that execute code. If it finds one, the text is not sent and a bar says:
  "This file runs code on your computer (`#eval`, line 12). [Run Lean anyway]".
- "Run anyway" holds for this file until it is closed, never for text written by an AI.
- Only the code-executing words block. `axiom`, `instance` and `notation` are normal
  while editing; they matter to the audit.
- The server is started without the API keys in its environment, like the checker.

This is a guard, not a sandbox.

## Approaches considered

| | Gain | Cost | |
|---|---|---|---|
| **A. `egui-pop-editors`** | Undo, selection, folding, error marks, completion and hover are there. MIT/Apache, same egui version (0.37) | Two months old, "may change in any release" | **chosen** |
| B. Own widget on egui | Full control | Rebuilds all of the above | no |
| C. Official goal panel in a web view | Richest goal view | No longer pure Rust; WebView2 needed | no |

`rustext-egui` was ruled out by its GPL licence, `egui_code_editor` because it lays out
the whole text on every frame and has no error marks.

A's risk is contained: the exact version is pinned, and only one file in the app knows
the crate. If it breaks or dies, that file is rewritten and nothing else.

## Parts

| Part | Where | Job |
|---|---|---|
| Lean connection | `proofcraft-core/src/lsp.rs` | Starts and stops `lean --server`, sends edits, receives goals, errors and progress. No UI, no async runtime: one reader thread, one channel |
| Document | `proofcraft-core/src/document.rs` | Text, file path, version, saved state, draft copy, guard result, audit state |
| Symbol input | `proofcraft-core/src/symbols.rs` | `\and` to `∧`. Table for the common symbols, written by us |
| Editor adapter | `proofcraft-app/src/editor_widget.rs` | The only file that uses `egui-pop-editors` |
| Editor tab | `proofcraft-app/src/editor_tab.rs` | Layout, buttons, goal and message panes |

Lean and Lake are found the way the checker does it (pinned toolchain, or the project's
own `lean-toolchain`; never elan's shim, never a silent download).

Rules for the connection:

- Edits are sent 150 ms after the last keystroke, as the whole text. Goals are asked for
  after an edit or a cursor move; an answer for an older version is thrown away.
- If the server dies it is restarted once; the second time a message says why, with a
  Restart button. Closing the app ends the whole process tree.
- The server is started when the Editor tab is first used, not with the app: with
  Mathlib it needs about 4 GB of memory.
- The interface never waits for Lean.

Measured on Goliath (2026-12-23, throwaway script): goal after an edit 20 to 115 ms with
Mathlib loaded, 27 to 313 ms without; error shown after 171 ms. First goal in a Mathlib file 145 s
with a cold disk cache on a busy machine, plus 82 s for `lake env`. So the first load needs a
progress display, and `lake env` should run once per project, as in leanforge.

## Steps

1. **Lean connection.** Tests against real Lean: goal at a position, error after a bad
   edit, late answers ignored, killed server restarts, nothing left running at the end.
2. **Editor tab.** Open, save, live goal, messages, error marks, symbol input, code guard.
   *Stop here: Sandra tries it.*
3. **Check button.** Runs the 0.2.1 audit on the text, shows what was proved and the axioms.
   For a ledger lemma the stored statement is the trusted statement.
4. **AI help.** "Fill this gap" sends the goal and the file to the chosen prover model. The
   answer is shown as a change to accept, and only if it passes the audit.
   "Open in editor" on ledger lemmas.
5. **Comfort.** Completion, hover, go to definition.

Steps 1 and 2 are released together at the earliest after Sandra has tried them.

## Where it stands (2026-12-24)

Steps 1 and 2 are built and on `main`, not in a release. Sandra tries them next.

Different from the plan above:

- The sketch shows a Check button. It comes with step 3; until then the status line
  always says "not audited".
- On this tab the list of research problems on the left is hidden: the editor works
  on a file and needs the width.
- A new text starts with a five-line example proof instead of an empty page.
- The draft copy holds one text. It is written two seconds after the last change and
  when the app closes, and removed on saving.
- Symbols are replaced when a space, a closing bracket or a comma follows the name.
  The table has 175 names (`crates/proofcraft-core/src/symbols.rs`).
- egui's own fonts lack the number-system letters and some signs. The app now adds the
  system's symbol fonts behind them (Windows: Segoe UI Symbol, Segoe UI, Cambria Math;
  Linux: DejaVu Sans Mono; macOS: Apple Symbols). On a system with none of these,
  those signs show as empty boxes.
- `egui-pop-editors` needs its companion `egui-pop-core` (theme and focus handling).
  Both are pinned exactly and used by `editor_widget.rs` only. The editor is drawn in
  proofcraft's own three skins; the rest of the app is not touched by that theme.
- The colouring of Lean code is our own and simple (keywords, common tactics, comments,
  strings, numbers, `sorry` in the error colour). It does not come from Lean.

Looked at in pictures, not in a window: `src/screenshots.rs` draws the tab without a
window in all three skins and saves PNG files. The first pictures showed the text
covering the status line, which no test had caught; that is fixed and now tested.
Not tried by hand: the mouse, scrolling, the file dialogs, Ctrl+wheel zoom.

Measured on Goliath without a window, while three other builds were running: a frame
while typing into a 2,000 line file took at most 1.8 ms in a release build and 56 ms in
a debug build (`cargo test -p proofcraft-app typing_into_a_long_file -- --ignored --nocapture`).

## Done means

- Each step has tests that failed before the code existed, and the usual gates pass
  (fmt, clippy, tests, smoke test) plus CI with real Lean.
- A 2,000 line file stays smooth while typing.
- Light and dark skins are readable, Ctrl+wheel zooms the editor too.
- No machine-specific paths. Works for someone who has no Lean yet: the tab says how to
  install it and still edits text.

## Calls made here, open to correction

- One file at a time in steps 1 to 5. No tabs for several files.
- Whole-text edits instead of small deltas: simpler, and fast enough in the measurement.
- Autosave only as a draft copy. The real file changes only on Save.
- The editor is not offered over MCP; agents have `proof_check_lean`.
