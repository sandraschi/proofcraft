# Roadmap

On 2026-12-22 the planned separate app "mathcraft" was folded into proofcraft
(Sandra's decision). proofcraft is the one Lean proving craft app; leanforge-mcp
stays the reference implementation until its core is ported here.

## 1. Make "verified" mean verified (before anything else)

Measured 2026-12-22 on v0.2.0: `proof_check_lean` returned `passed: true` for a
proof of `1 = 2` from an invented `axiom cheat : False`, for a theorem named
`riemann_hypothesis` that states `True`, for an empty file, and for a file whose
`#eval` ran code on the host. Further gaps, from reading the code:

- A problem becomes `Verified` when two LLM calls say PASS; Lean is not involved.
- `parse_verdict_response` accepts any first line containing "PASS", including
  "DOES NOT PASS".
- The verifiers are not shown the problem statement, only the draft.
- `lean` is called without a pinned toolchain or a timeout. With elan's default
  `stable`, a new Lean release makes the app hang on a silent download.
- `sorry` inside a block comment rejects a valid proof.
- CI runs tests that need Lean on a runner without Lean, so it is red.

Fix: port leanforge-mcp `core/audit.py` (lexical guard, elaborated statement and
definition hashes, axiom check), separate "LLM-reviewed" from "Lean-verified" in
model and UI, strict verdict parsing, pinned toolchain, timeout with process
tree kill, and tests for each cheat above.

## 2. Port the leanforge proof loop

Hammer pass, whole-proof mode for prover models (Goedel-Prover-V2), compile pool,
per-job cost cap, benchmark ladder. No Python sidecar.

## 3. Hardware profiles

From one gaming GPU to DGX Spark, Mac Studio and GPU racks: [HARDWARE.md](HARDWARE.md).

## 4. Background reading in the Help Center

[CHRONICLE.md](CHRONICLE.md): recent machine-proof results and how far each one
has been checked.
