## proofcraft v0.2.1 (2026-12-22)

**Please update from v0.2.0.** Its Lean check could be fooled: it accepted a proof of `1 = 2` from an invented axiom, a "Riemann hypothesis" that only states `True`, and empty files, and it ran `#eval` code from the file being checked.

### Fixed
- Every Lean check now goes through an acceptance audit. Rejected: `sorry`, invented axioms, code execution, instances and notation that change meaning, files that prove nothing.
- An LLM verifier that answers "DOES NOT PASS" no longer counts as a pass, and verifiers now see the problem statement.
- Lean runs from a fixed version (v4.36.0) if installed, never downloads one by itself, and is stopped after 5 minutes. At most four checks run at once.

### Changed
- Problems marked "Verified" are now "LLM-Reviewed". Two LLMs accepted them; Lean did not check them.
- "Lean verified" marks set by v0.2.0 on your own lemmas are cleared once. The Lean code is kept; formalize again to re-check.
- `check-lean` accepts an optional `--statement` and then checks that exactly this statement was proved. Results list the theorems and the axioms they use.

### Good to know
- Only lemmas can be checked by Lean so far, not whole problems.
- When an LLM formalizes a lemma it also writes the Lean statement. Read it before you trust the result.
- For Lean checks, install [elan](https://github.com/leanprover/elan) and run `elan toolchain install leanprover/lean4:v4.36.0`.

### Downloads
- `proofcraft-0.2.1-setup.exe`: installer for the current user
- `proofcraft-app.exe`: the app, no installation needed
- `proofcraft-mcp.exe`: command line and MCP server
