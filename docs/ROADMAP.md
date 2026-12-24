# Roadmap

On 2026-12-22 the planned separate app "mathcraft" was folded into proofcraft
(Sandra's decision). proofcraft is the one Lean proving craft app; leanforge-mcp
stays the reference implementation until its core is ported here.

## 1. Make "verified" mean verified: done 2026-12-22

v0.2.0 accepted a proof of `1 = 2` from an invented axiom, a "Riemann hypothesis"
that states `True`, empty files, and files that ran code through `#eval`. Two LLM
calls saying PASS made a problem `Verified`. All of this is fixed and covered by
tests (`crates/proofcraft-core/src/checker_tests.rs`); see CHANGELOG.md.

Still open:

- A whole problem cannot become Lean-verified yet, only lemmas can. The best
  status a problem reaches is `LLM-Reviewed`. This needs the proof loop below.
- When a lemma is formalized, the LLM writes the Lean statement as well as the
  proof. A person has to compare it with the lemma.
- No replay in an independent kernel, no OS sandbox.

## 1b. Lean editor with live goal view: steps 1 and 2 of 5 done 2026-12-24

A tab to finish by hand what the AI provers write: [EDITOR_DESIGN.md](EDITOR_DESIGN.md).
Done: the connection to Lean and the editor tab. Open: the Check button with the
audit, AI help for a gap, completion and hover.

## 2. Port the leanforge proof loop

Hammer pass, whole-proof mode for prover models (Goedel-Prover-V2), compile pool,
per-job cost cap, benchmark ladder. No Python sidecar.

## 3. Hardware profiles

From one gaming GPU to DGX Spark, Mac Studio and GPU racks: [HARDWARE.md](HARDWARE.md).

## 4. Background reading in the Help Center

[CHRONICLE.md](CHRONICLE.md): recent machine-proof results and how far each one
has been checked.
