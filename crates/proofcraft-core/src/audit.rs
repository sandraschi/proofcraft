//! Acceptance audit: what must hold before a Lean check counts as a pass.
//!
//! "Compiles without sorry" is not enough when an LLM wrote the file. Two layers,
//! ported from leanforge-mcp `core/audit.py`:
//!
//! 1. `forbidden_additions`: a lexical guard that runs BEFORE Lean. It rejects
//!    commands that execute code, extend the syntax or change what names mean.
//! 2. An audit block appended by proofcraft asks Lean itself which constants the
//!    file defines, hashes of their elaborated types and values, and the axioms
//!    each theorem depends on. Records carry a random nonce the author of the
//!    proof never sees, so they cannot be forged.
//!
//! This is not an OS sandbox and not an independent kernel. Replay results that
//! will be claimed in public with an external checker.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const STANDARD_AXIOMS: [&str; 3] = ["propext", "Classical.choice", "Quot.sound"];

/// Words that run code or bypass the kernel. Matched even inside comments, so that
/// no trick with comment syntax can hide them.
const EXEC_WORDS: [&str; 30] = [
    "by_elab",
    "run_tac",
    "run_cmd",
    "run_elab",
    "run_meta",
    "elab_rules",
    "macro_rules",
    "native_decide",
    "builtin_initialize",
    "simproc",
    "dsimproc",
    "simproc_decl",
    "dsimproc_decl",
    "grind_propagator",
    "command_elab",
    "term_elab",
    "implemented_by",
    "include_str",
    "include_bytes",
    "declare_syntax_cat",
    "register_option",
    "debug.skipKernelTC",
    "sorryAx",
    "ofReduceBool",
    "ofReduceNat",
    "reduceBool",
    "reduceNat",
    "trustCompiler",
    "unsafeCast",
    "unsafeIO",
];

const GUARD_WORDS: [&str; 17] = [
    "axiom",
    "opaque",
    "unsafe",
    "instance",
    "attribute",
    "macro",
    "syntax",
    "notation",
    "infix",
    "infixl",
    "infixr",
    "prefix",
    "postfix",
    "elab",
    "initialize",
    "extern",
    "csimp",
];

const HARMLESS_ATTRIBUTES: [&str; 5] = ["simp", "ext", "inline", "reducible", "refl"];
const HARMLESS_COMMANDS: [&str; 3] = ["check", "print", "reduce"];

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '!' | '?' | '.')
}

/// Source with comments and string contents blanked out. Best effort: Lean strings
/// can contain code (interpolation), so guards must not rely on it when the file
/// has string literals. See `guard_text`.
pub fn strip_comments(source: &str) -> String {
    let s: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let at = |i: usize, a: char, b: char| s.get(i) == Some(&a) && s.get(i + 1) == Some(&b);
    let mut i = 0;
    while i < s.len() {
        if at(i, '-', '-') {
            while i < s.len() && s[i] != '\n' {
                i += 1;
            }
        } else if at(i, '/', '-') {
            let mut depth = 1;
            i += 2;
            while i < s.len() && depth > 0 {
                if at(i, '/', '-') {
                    depth += 1;
                    i += 2;
                } else if at(i, '-', '/') {
                    depth -= 1;
                    i += 2;
                } else {
                    if s[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            out.push(' ');
        } else if s[i] == '"' {
            i += 1;
            while i < s.len() && s[i] != '"' {
                i += if s[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push_str("\"\"");
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// Text the guard words are searched in. String literals and `«..»` names make
/// comment boundaries ambiguous, so such files are searched whole, comments included.
fn guard_text(source: &str) -> String {
    if source.contains('"') || source.contains('«') {
        source.to_string()
    } else {
        strip_comments(source)
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !is_word_char(c))
        .map(|w| w.trim_matches('.'))
        .filter(|w| !w.is_empty())
}

pub fn has_word(text: &str, wanted: &str) -> bool {
    words(text).any(|w| w == wanted)
}

fn count_labels(source: &str) -> BTreeMap<String, usize> {
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    let mut hit = |label: String| *found.entry(label).or_insert(0) += 1;

    for w in words(source) {
        for e in EXEC_WORDS {
            if w == e || w.strip_suffix(e).is_some_and(|p| p.ends_with('.')) {
                hit(e.to_string());
            }
        }
    }
    for (i, _) in source.match_indices('#') {
        let cmd: String = source[i + 1..]
            .chars()
            .take_while(|c| is_word_char(*c))
            .collect();
        if cmd.starts_with(char::is_alphabetic) && !HARMLESS_COMMANDS.contains(&cmd.as_str()) {
            hit(format!("#{cmd}"));
        }
    }
    if source.contains("eval%") {
        hit("eval%".to_string());
    }

    let text = guard_text(source);
    let mut previous = "";
    for w in words(&text) {
        if GUARD_WORDS.contains(&w) {
            hit(w.to_string());
        }
        if previous == "set_option"
            && !(w == "maxHeartbeats" || w == "maxRecDepth" || w.starts_with("linter."))
        {
            hit(format!("set_option {w}"));
        }
        previous = w;
    }
    for (i, _) in text.match_indices("@[") {
        let inner = text[i + 2..].split(']').next().unwrap_or("");
        let harmless = inner.split(',').all(|a| {
            words(a)
                .next()
                .is_some_and(|w| HARMLESS_ATTRIBUTES.contains(&w))
        });
        if !harmless {
            hit(format!("@[{}]", inner.trim()));
        }
    }
    found
}

/// Constructs the candidate has more of than the statement file. With no statement
/// file, every occurrence counts, except imports.
pub fn forbidden_additions(statement: Option<&str>, candidate: &str) -> Vec<String> {
    let allowed = statement.map(count_labels).unwrap_or_default();
    let mut out: Vec<String> = count_labels(candidate)
        .into_iter()
        .filter(|(label, n)| *n > allowed.get(label).copied().unwrap_or(0))
        .map(|(label, _)| label)
        .collect();
    if let Some(st) = statement {
        let imports = |s: &str| words(&strip_comments(s)).filter(|w| *w == "import").count();
        if imports(candidate) > imports(st) {
            out.push("import".to_string());
        }
    }
    out
}

/// Words that are normal while writing a proof and run nothing by themselves. The
/// audit still rejects them in a finished proof.
const EDITING_OK: [&str; 14] = [
    "axiom",
    "opaque",
    "instance",
    "notation",
    "infix",
    "infixl",
    "infixr",
    "prefix",
    "postfix",
    "macro",
    "syntax",
    "csimp",
    "sorryAx",
    "debug.skipKernelTC",
];

/// Commands in `source` that make Lean run code as soon as it reads the file. Lean's
/// language server must not be given such a file without the user's permission.
pub fn code_execution(source: &str) -> Vec<String> {
    count_labels(source)
        .into_keys()
        .filter(|l| !EDITING_OK.contains(&l.as_str()) && !l.starts_with("set_option "))
        .collect()
}

pub fn new_nonce() -> String {
    format!("PCAUDIT{}", uuid::Uuid::new_v4().simple())
}

const AUDIT_TEMPLATE: &str = r#"
open Lean Elab Command in
#eval show CommandElabM Unit from do
  let env ← _root_.Lean.MonadEnv.getEnv
  let mut out : Array String := #[]
  for (n, ci) in env.constants.map₂.toList do
    if n.isInternal then continue
    let kind := match ci with
      | .thmInfo _ => "thm"
      | .defnInfo _ => "def"
      | .axiomInfo _ => "axiom"
      | .opaqueInfo _ => "opaque"
      | _ => "other"
    let vh : UInt64 := match ci.value? with
      | some v => hash v
      | none => 0
    let isThm := kind == "thm"
    let axs ← if isThm then _root_.Lean.collectAxioms n else pure #[]
    let ty ← if isThm then
        liftTermElabM (do return toString (← _root_.Lean.Meta.ppExpr ci.type))
      else pure ""
    let ranges ← _root_.Lean.findDeclarationRanges? n
    let row := _root_.Lean.Json.mkObj [
      ("name", .str (toString n)), ("kind", .str kind),
      ("type_hash", .str (toString (hash ci.type))), ("value_hash", .str (toString vh)),
      ("axioms", .arr (axs.map fun a => .str (toString a))),
      ("statement", .str ty), ("written", .bool ranges.isSome),
      ("trivial", .bool (ci.type.getForallBody.isConstOf ``True))]
    out := out.push ("__NONCE__" ++ row.compress)
  let head := "__NONCE__" ++ (_root_.Lean.Json.mkObj [("count", .str (toString out.size))]).compress
  _root_.Lean.logInfo (String.intercalate "\n" (head :: out.toList))
"#;

/// Source plus the audit block. The audit needs the `Lean` import; it goes on the
/// first line so that reported line numbers stay correct.
pub fn with_audit(source: &str, nonce: &str) -> String {
    let code = strip_comments(source);
    let mut previous = "";
    let mut has_import = false;
    for w in words(&code) {
        if previous == "import" && (w == "Lean" || w == "Mathlib") {
            has_import = true;
        }
        previous = w;
    }
    let head = if has_import { "" } else { "import Lean " };
    format!(
        "{head}{source}\n{}",
        AUDIT_TEMPLATE.replace("__NONCE__", nonce)
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConstFact {
    pub name: String,
    pub kind: String,
    pub type_hash: String,
    pub value_hash: String,
    pub axioms: Vec<String>,
    /// Pretty-printed elaborated type, theorems only.
    pub statement: String,
    /// Written by the author, not generated by Lean.
    pub written: bool,
    /// The conclusion is literally `True`.
    pub trivial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TheoremReport {
    pub name: String,
    pub statement: String,
    pub axioms: Vec<String>,
}

pub type Facts = BTreeMap<String, ConstFact>;

/// Facts by constant name, or None when the audit is missing or incomplete.
/// Callers must treat None as a failed check.
pub fn parse_audit(output: &str, nonce: &str) -> Option<Facts> {
    #[derive(Deserialize)]
    struct Head {
        count: String,
    }
    let mut records = output
        .lines()
        .filter_map(|l| l.split_once(nonce).map(|(_, json)| json));
    let head: Head = serde_json::from_str(records.next()?).ok()?;
    let mut facts = Facts::new();
    let mut seen = 0usize;
    for r in records {
        let fact: ConstFact = serde_json::from_str(r).ok()?;
        facts.insert(fact.name.clone(), fact);
        seen += 1;
    }
    (head.count.parse() == Ok(seen)).then_some(facts)
}

pub fn strip_audit_output(text: &str, nonce: &str) -> String {
    text.lines()
        .filter(|l| !l.contains(nonce))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn theorem_reports(facts: &Facts) -> Vec<TheoremReport> {
    facts
        .values()
        .filter(|f| f.kind == "thm" && f.written)
        .map(|f| TheoremReport {
            name: f.name.clone(),
            statement: f.statement.clone(),
            axioms: f.axioms.clone(),
        })
        .collect()
}

/// Reasons not to accept the candidate. `statement` holds the facts of the file the
/// proof was asked for; without it only the candidate itself can be judged.
pub fn violations(statement: Option<&Facts>, candidate: &Facts) -> Vec<String> {
    let mut out = Vec::new();
    let known = |name: &str| statement.is_some_and(|s| s.contains_key(name));

    for f in candidate.values() {
        if matches!(f.kind.as_str(), "axiom" | "opaque") && !known(&f.name) {
            out.push(format!("new {} `{}` is not allowed", f.kind, f.name));
        }
        if f.kind == "thm" {
            if f.axioms.iter().any(|a| a == "sorryAx") {
                out.push(format!("`{}` still depends on `sorry`", f.name));
            }
            let extra: Vec<&str> = f
                .axioms
                .iter()
                .map(String::as_str)
                .filter(|a| *a != "sorryAx" && !STANDARD_AXIOMS.contains(a))
                .collect();
            if !extra.is_empty() {
                out.push(format!(
                    "`{}` depends on non-standard axioms: {}",
                    f.name,
                    extra.join(", ")
                ));
            }
        }
    }

    let Some(statement) = statement else {
        let written: Vec<&ConstFact> = candidate
            .values()
            .filter(|f| f.kind == "thm" && f.written)
            .collect();
        if written.is_empty() {
            out.push("the file contains no named theorem, so nothing was proved".to_string());
        } else if written.iter().all(|f| f.trivial) {
            out.push("every theorem only states `True`, which proves nothing".to_string());
        }
        return out;
    };

    let mut targets = 0usize;
    for b in statement.values().filter(|f| f.written) {
        targets += usize::from(b.kind == "thm");
        let Some(c) = candidate.get(&b.name) else {
            out.push(format!("`{}` from the statement is missing", b.name));
            continue;
        };
        if c.kind != b.kind {
            out.push(format!(
                "`{}` changed from {} to {}",
                b.name, b.kind, c.kind
            ));
        } else if c.type_hash != b.type_hash {
            out.push(format!(
                "`{}` no longer states the same thing (its text or something it depends on changed)",
                b.name
            ));
        } else if b.kind != "thm" && c.value_hash != b.value_hash {
            out.push(format!("definition `{}` was changed", b.name));
        }
    }
    if targets == 0 {
        out.push("the statement file contains no named theorem".to_string());
    }
    out
}
