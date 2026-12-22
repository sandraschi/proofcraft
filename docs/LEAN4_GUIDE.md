# Lean 4 Core Formal Verification Guide

`proofcraft` integrates **Lean 4** directly into the Verified Ledger and round pipeline as a mechanical truth anchor.

## 1. Automatic Detection & Anti-Cheating Guard

- **Toolchain resolution:** Automatically finds `lean` on `PATH` or in `%USERPROFILE%\.elan\bin\lean.exe` (shown in the bottom status bar, e.g. `Lean (version 4.36.0...)`).
- **Acceptance audit:** Lean exiting `0` is not enough when an LLM wrote the file. Before Lean runs, `proofcraft` refuses files that execute code (`#eval`, `run_cmd`, ...), extend the syntax, or add `axiom`, `instance`, `notation` and similar. After Lean runs, it asks Lean which axioms each theorem rests on and rejects `sorry` and anything beyond `propext`, `Classical.choice` and `Quot.sound`. Files with no named theorem, or whose theorems only state `True`, are rejected too.
- **Statement check:** pass the trusted statement (`--statement`, proof may be `sorry`) and the proof must establish exactly that, with unchanged definitions.
- **What a pass does not tell you:** without `--statement`, a pass only means the listed statements hold. A false idea can hide in a wrong definition or a weaker claim, so read them. The audit is not a sandbox and not an independent kernel; replay important results with an external checker.
- **Pinned toolchain and time limit:** Lean v4.36.0 is used if installed through elan, else the newest installed release. Checks stop after 5 minutes, and at most four run at once.
- **One-click & Auto-formalization:** Click **Formalize & Check in Lean 4** on any lemma in the ledger, or enable **Auto-formalize promoted lemmas in Lean 4** in Settings (`Ctrl+,`).

---

## 2. Runnable Pure Lean 4 Examples (No Mathlib Required)

All of these run directly in **Verified Ledger -> Lean 4 Formal Verification**:

### Example 1: Telescoping Potential Descent (Cogentic Theorem 1 Backbone)
```lean
def sumStep (f : Nat -> Int) : Nat -> Int
  | 0 => 0
  | n + 1 => sumStep f n + (f n - f (n + 1))

theorem telescoping_potential (f : Nat -> Int) (T : Nat) :
    sumStep f T = f 0 - f T := by
  induction T with
  | zero => simp [sumStep]
  | succ k ih =>
    simp [sumStep, ih]
    omega

theorem potential_nonneg_step_bound (f : Nat -> Int) (T : Nat)
    (h_nonneg : f T >= 0) :
    sumStep f T <= f 0 := by
  rw [telescoping_potential]
  omega
```

### Example 2: Square Non-negativity & AM-GM Inequality
```lean
theorem int_sq_nonneg (x : Int) : 0 <= x * x := by
  rcases Int.le_total 0 x with h | h
  · exact Int.mul_nonneg h h
  · have hn : 0 <= -x := by omega
    have eq : x * x = (-x) * (-x) := by rw [Int.neg_mul_neg]
    rw [eq]
    exact Int.mul_nonneg hn hn

theorem am_gm_int (a b : Int) : 2 * (a * b) <= a * a + b * b := by
  have hsq : 0 <= (a - b) * (a - b) := int_sq_nonneg (a - b)
  have hexp : (a - b) * (a - b) = a * a - a * b - b * a + b * b := by
    simp only [Int.sub_mul, Int.mul_sub]
    omega
  have hcomm : b * a = a * b := Int.mul_comm b a
  omega
```

### Example 3: Sum of First n Naturals (Induction)
```lean
def sumTo : Nat -> Nat
  | 0 => 0
  | n + 1 => sumTo n + (n + 1)

theorem sumTo_formula (n : Nat) : 2 * sumTo n = n * (n + 1) := by
  induction n with
  | zero => rfl
  | succ k ih =>
    simp [sumTo, Nat.mul_add, Nat.add_mul, ih]
    omega
```
