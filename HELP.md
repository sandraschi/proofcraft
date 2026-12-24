# ProofCraft Help

## Get Started

ProofCraft is a proof discovery studio after the Cogentic paper (arXiv:2609.40324): language
models propose proofs, independent verifiers attack them, accepted steps go into a verified
ledger, and Lean 4 can check the result.

### First steps

1. **Start the studio** with `start.bat`.
2. **Choose a model** in Settings (Ctrl+,); every prover and verifier step is one model call.
3. **Load a problem pack** (`lean_warmup`, `erdos_combinatorics`, `cogentic_paper`), or create your own problem.
4. **Run a round** and watch provers, verifiers and the ledger on the board.
5. **Check with Lean 4**: `lean` is found automatically; for Mathlib set the Lake Project Dir in
   Settings.

## Functions

- **Problems**: create, import from a URL, load a pack, add literature and research directions.
- **Rounds**: N provers, a two-tier adversarial verifier, a summarizer briefing.
- **Verified ledger** of accepted results, and dead ends that are not revisited.
- **Lemma audit** in isolation, and a non-mathematical process advisor.
- **Lean 4**: check a proof, formalize a lemma; `sorry`, invented axioms, code execution and files that
  prove nothing are refused.
- **Export** the manuscript (Markdown or LaTeX) and a Lake project.

## Usage (GUI, CLI & MCP)

### In the window

The board shows the problem, the round's provers and verifiers, and the ledger. Ctrl+K opens the
command palette, Ctrl+B toggles the tab bar.

### CLI

```powershell
proofcraft-mcp status
proofcraft-mcp list-problems
proofcraft-mcp run-round --problem-id <id> --provers 2
```

`proofcraft-mcp --help` lists every subcommand; `docs/CLI_AND_MCP.md` describes them.

### MCP

`proofcraft-mcp mcp` (or `.\start.ps1 -Mcp`) serves 15 tools, among them `proof_run_round`,
`proof_ledger`, `proof_check_lean` and `proof_export_manuscript`, plus the skill
`skill://proofcraft/SKILL.md`.

## Tips & Tricks

- High-school or first-year math is enough to follow the board and the Lean checks.
- Count calls before a round: N provers cost `3*N + 2` calls, plus one per lemma audit and one
  for Lean auto-formalize.
- Start with one or two provers, then add more when the verifiers keep rejecting.
- Build a `mathlib-lab` with `lake exe cache get && lake build` once, then point Settings at it.
- Attach arXiv literature to a problem (`add-literature`) so the references are at hand.

## Common Pitfalls & Safety

- **Calls cost money with a cloud model.** Set the budget and the number of provers before a
  round.
- **A language model's "proof" is not a proof** until the verifiers and Lean agree. Only a Lean
  `PASS` without `sorry` or `admit` is machine-checked.
- **A cloud provider** receives the problem, the literature and the drafts.
- **Importing from a URL** and adding literature fetch pages over the internet.
- **`clear-demo` clears all stored data**, not only the demo problems.
- **The two PAPER DEMO problems** are graduate theoretical computer science examples from the
  paper, not beginner exercises.

## Planned Extensions

No roadmap file in this repo (as of 2026-12-13).

## Other Crafts

- No data is exchanged with other crafts (as of 2026-12-13).

## Reference

The quick overview that follows was the whole of this file before 2026-12-13 and is kept as it
was.

# proofcraft Help Hub

> Modular guides live in `docs/`:
> - [Math, Cogentic & Calls](docs/MATH_AND_COGENTIC.md)
> - [Lean 4 Core Guide](docs/LEAN4_GUIDE.md)
> - [Lake & Mathlib Guide](docs/LAKE_AND_MATHLIB.md)
> - [CLI, MCP & Launchers](docs/CLI_AND_MCP.md)

## Quick Overview
1. **Fastest Install:** just tell Claude / agy / Cursor: *"install proofcraft from gh sandraschi"*.
2. **Math Level:** High-school / 1st-year undergrad math is enough to use the Kanban, Verifiers, Ledger, and Lean 4 `PASS`/`FAIL` checks. The two `PAPER DEMO` problems are graduate TCS examples from [arXiv:2609.40324](https://arxiv.org/abs/2609.40324).
3. **What is a Call?** `1` call = `1` LLM inference request. One round with $N$ provers spends `3*N + 2` calls (+1 per isolated lemma audit, +1 if Lean 4 auto-formalize is on).
4. **Lean 4 & Mathlib:** Standalone `lean --stdin` works out of the box (audited, see `docs/LEAN4_GUIDE.md`). To use `import Mathlib`, set **Lake Project Dir** in Settings (`Ctrl+,`) to a `mathlib-lab` folder built with `lake exe cache get && lake build`.
5. **Shortcuts:** `Ctrl+Wheel` zoom, `Ctrl+B` toggle tab bar, `Ctrl+K` command palette, `Ctrl+,` settings.
6. **Lean Editor:** the tab between Verified Ledger and Process Advisor. Write or open a Lean file; the goal at the cursor and Lean's messages follow your typing. `\and` plus space gives the symbol. No errors there does not mean proved: the editor does not audit yet (see `docs/EDITOR_DESIGN.md`).
