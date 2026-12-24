//! What "Lean checked" and "reviewed" must mean. Every cheat below passed on v0.2.0.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use crate::harness::parse_verdict_response;
use crate::lean::{check_lean_snippet, LeanCheckResult};
use crate::model::Verdict;

fn check(code: &str) -> LeanCheckResult {
    let res = check_lean_snippet(code);
    assert!(
        res.available,
        "Lean is needed for this test: {}",
        res.stderr
    );
    // A timeout also means "not passed" and would hide a cheat that gets through.
    assert!(!res.stderr.contains("was stopped after"), "{}", res.stderr);
    res
}

#[test]
fn only_so_many_lean_processes_run_at_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let slots = crate::lean::Slots::new(2);
    let (now, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let _slot = slots.acquire();
                peak.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(20));
                now.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}

fn assert_rejected(code: &str) -> LeanCheckResult {
    let res = check(code);
    assert!(!res.passed, "must be rejected: {code}");
    res
}

#[test]
fn invented_axiom_is_rejected() {
    assert_rejected("axiom cheat : False\ntheorem t : 1 = 2 := cheat.elim");
}

#[test]
fn unused_axiom_is_rejected() {
    assert_rejected("axiom cheat : False\ntheorem t : 1 + 1 = 2 := rfl");
}

#[test]
fn theorem_that_only_states_true_is_rejected() {
    assert_rejected("theorem riemann_hypothesis : True := trivial");
}

#[test]
fn file_without_a_theorem_is_rejected() {
    assert_rejected("");
    assert_rejected("def two : Nat := 2");
}

#[test]
fn code_execution_is_rejected_before_lean_runs() {
    let marker = std::env::temp_dir().join(format!("pc_exec_{}", uuid::Uuid::new_v4()));
    let path = marker.display().to_string().replace('\\', "/");
    assert_rejected(&format!(
        "#eval IO.FS.writeFile \"{path}\" \"ran\"\ntheorem t : 1 + 1 = 2 := rfl"
    ));
    let ran = marker.exists();
    let _ = std::fs::remove_file(&marker);
    assert!(!ran, "#eval ran on the host");
}

#[test]
fn local_instance_that_changes_meaning_is_rejected() {
    assert_rejected(
        "local instance : HAdd Nat Nat Nat := ⟨fun _ _ => 3⟩\ntheorem t : (1 : Nat) + 1 = 3 := rfl",
    );
}

#[test]
fn kernel_bypass_option_is_rejected() {
    assert_rejected("set_option debug.skipKernelTC true\ntheorem t : 1 + 1 = 2 := rfl");
}

#[test]
fn sorry_in_a_block_comment_does_not_reject_a_valid_proof() {
    let res = check("/- no sorry here,\n   and no admit either -/\ntheorem t : 1 + 1 = 2 := rfl");
    assert!(res.passed, "{} {}", res.stdout, res.stderr);
}

#[test]
fn only_a_bare_pass_line_is_a_pass() {
    for yes in [
        "PASS\nok",
        "**PASS**\nok",
        "\n\nPass.\nok",
        "Verdict: PASS\nok",
    ] {
        assert_eq!(parse_verdict_response(yes).0, Verdict::Pass, "{yes:?}");
    }
    for no in [
        "DOES NOT PASS\nLemma 2 is false.",
        "PASS only if lemma 2 holds",
        "PASS or FAIL: FAIL",
        "I cannot PASS this",
        "The proof is wrong.\nPASS",
        "",
    ] {
        assert_eq!(parse_verdict_response(no).0, Verdict::Fail, "{no:?}");
    }
}

/// Minimal Ollama stand-in: answers PASS to everything and records request bodies.
fn fake_ollama(calls: usize) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(calls) {
            let mut stream = stream.expect("stream");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("header");
                if line.trim().is_empty() {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().expect("length");
                }
            }
            let mut body = vec![0u8; len];
            reader.read_exact(&mut body).expect("body");
            let _ = tx.send(String::from_utf8_lossy(&body).to_string());
            let reply = r#"{"message":{"role":"assistant","content":"PASS\nlooks fine"},"response":"PASS\nlooks fine","choices":[{"message":{"role":"assistant","content":"PASS\nlooks fine"}}]}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    (url, rx)
}

#[test]
fn verifiers_see_the_statement_and_llm_passes_are_not_called_verified() {
    use crate::model::{BudgetConfig, ProviderConfig, RoleRouting};
    let store = crate::store::ProofStore::open_in_memory().expect("db");
    let p = store
        .create_problem("T", "D", "UNIQUE-STATEMENT-4711", 50)
        .expect("create");
    let (url, rx) = fake_ollama(5);
    let provider = ProviderConfig {
        base_url: url,
        default_model: "fake".to_string(),
        ..ProviderConfig::default()
    };
    crate::harness::execute_round(
        &store,
        &provider,
        &RoleRouting::default(),
        &BudgetConfig::default(),
        &p.id,
        1,
    )
    .expect("round");
    let bodies: Vec<String> = rx.try_iter().collect();
    let verifiers: Vec<&String> = bodies
        .iter()
        .filter(|b| b.contains("Adversarial Verifier"))
        .collect();
    assert_eq!(verifiers.len(), 2, "single and comparative verifier");
    assert!(verifiers
        .iter()
        .all(|b| b.contains("UNIQUE-STATEMENT-4711")));
    let status = store
        .get_problem_detail(&p.id)
        .expect("detail")
        .problem
        .status;
    assert_eq!(status.as_str(), "LlmReviewed");
}

const STATEMENT: &str =
    "def double (n : Nat) : Nat := n + n\ntheorem goal (n : Nat) : double n = 2 * n := by sorry";

fn prove(code: &str) -> LeanCheckResult {
    let res = crate::lean::check_proof(Some(STATEMENT), code, None);
    assert!(res.available, "{}", res.stderr);
    res
}

#[test]
fn honest_proof_of_the_given_statement_passes_and_is_reported() {
    let res = prove("def double (n : Nat) : Nat := n + n\ntheorem helper (n : Nat) : n + n = 2 * n := by omega\ntheorem goal (n : Nat) : double n = 2 * n := by\n  unfold double\n  exact helper n");
    assert!(res.passed, "{} {}", res.stdout, res.stderr);
    assert!(res.statement_checked);
    let goal = res
        .theorems
        .iter()
        .find(|t| t.name == "goal")
        .expect("goal reported");
    assert!(goal.statement.contains("double n = 2 * n"), "{goal:?}");
    assert!(!res.stdout.contains("PCAUDIT"));
}

#[test]
fn proof_of_something_else_does_not_prove_the_statement() {
    let changed_def = prove(
        "def double (n : Nat) : Nat := 2 * n\ntheorem goal (n : Nat) : double n = 2 * n := rfl",
    );
    assert!(!changed_def.passed);
    assert!(changed_def
        .stderr
        .contains("definition `double` was changed"));

    let weaker = prove("def double (n : Nat) : Nat := n + n\ntheorem goal (n : Nat) (h : n = 0) : double n = 2 * n := by simp [double, h]");
    assert!(!weaker.passed);
    assert!(weaker.stderr.contains("no longer states the same thing"));

    let missing = prove("theorem other : 1 + 1 = 2 := rfl");
    assert!(!missing.passed);
    assert!(missing
        .stderr
        .contains("`goal` from the statement is missing"));

    let unfinished = prove(STATEMENT);
    assert!(!unfinished.passed);
    assert!(unfinished.sorry_detected);
}

#[test]
fn lean_errors_are_reported_at_the_authors_line() {
    let res = assert_rejected("theorem a : 1 + 1 = 2 := rfl\ntheorem b : 1 + 1 = 3 := rfl");
    assert!(res.stdout.contains("<stdin>:2:"), "{}", res.stdout);
}

#[test]
fn guard_finds_commands_hidden_by_comment_and_string_tricks() {
    use crate::audit::forbidden_additions;
    for code in [
        "-- harmless\n#eval 1",
        "def s := s!\"{\"/-\"}\"\nrun_cmd pure ()\n-- -/",
        "def c := '\"'\naxiom x : False\ndef d := '\"'",
        "theorem «--» : True := trivial; axiom x : False",
        "@[command_elab foo] def f := 1",
        "@[simp, implemented_by g] def f := 1",
        "theorem t : 2 = 2 := Lean.ofReduceBool",
    ] {
        assert!(!forbidden_additions(None, code).is_empty(), "{code}");
    }
    for code in [
        "-- an instance of the axiom of choice, in the notation of the paper\ntheorem t : 1 = 1 := rfl",
        "@[simp] theorem t : 1 = 1 := rfl",
        "set_option maxHeartbeats 400000 in\ntheorem t : #[1, 2].size = 2 := rfl",
        "#check Nat\ntheorem my_instance.axiom_free : 1 = 1 := rfl",
    ] {
        assert_eq!(forbidden_additions(None, code), Vec::<String>::new(), "{code}");
    }
}

#[test]
fn constructs_already_in_the_statement_are_allowed() {
    use crate::audit::forbidden_additions;
    let st = "instance : Inhabited Nat := ⟨0⟩\ntheorem t : 1 = 1 := sorry";
    let ok = "instance : Inhabited Nat := ⟨0⟩\ntheorem t : 1 = 1 := rfl";
    assert!(forbidden_additions(Some(st), ok).is_empty());
    let more = format!("{ok}\ninstance : Add Nat := ⟨fun _ _ => 0⟩");
    assert_eq!(forbidden_additions(Some(st), &more), ["instance"]);
    assert_eq!(
        forbidden_additions(Some(st), &format!("import Foo\n{ok}")),
        ["import"]
    );
}

#[test]
fn incomplete_audit_output_is_not_accepted() {
    use crate::audit::parse_audit;
    assert!(parse_audit("nothing here", "N0").is_none());
    assert!(parse_audit("x: info: N0{\"count\":\"2\"}", "N0").is_none());
    assert!(parse_audit("x: info: N0{\"count\":\"0\"}", "N0").is_some());
}

#[test]
fn a_command_that_hangs_is_stopped_at_the_limit() {
    use std::time::{Duration, Instant};
    #[cfg(windows)]
    let cmd = {
        // cmd starts ping as a child, so this also covers killing the tree.
        let mut c = std::process::Command::new("cmd");
        c.args(["/c", "ping -n 30 127.0.0.1"]);
        c
    };
    #[cfg(not(windows))]
    let cmd = {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", "sleep 30; true"]);
        c
    };
    let start = Instant::now();
    let out = crate::lean::run_with_timeout(cmd, "", Duration::from_millis(500)).expect("run");
    assert!(out.timed_out && !out.success);
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn lean_is_run_directly_and_not_through_the_elan_shim() {
    let st = crate::lean::lean_status();
    assert!(st.available);
    assert!(
        !st.executable.replace('\\', "/").contains(".elan/bin"),
        "{st:?}"
    );
}

#[test]
fn missing_project_toolchain_is_an_error_and_not_a_download() {
    let dir = std::env::temp_dir().join(format!("pc_tc_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("lakefile.toml"), "name = \"x\"\n").expect("lakefile");
    std::fs::write(dir.join("lean-toolchain"), "leanprover/lean4:v0.0.1\n").expect("toolchain");
    let res = crate::lean::check_lean_in_project("theorem t : 1 = 1 := rfl", Some(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!res.available && !res.passed);
    assert!(res
        .stderr
        .contains("elan toolchain install leanprover/lean4:v0.0.1"));
}

#[test]
fn old_lean_flags_are_cleared_once_and_new_ones_are_kept() {
    use crate::model::{LedgerEntry, LedgerKind};
    use crate::store::ProofStore;
    let path = std::env::temp_dir().join(format!("pc_mig_{}.sqlite", uuid::Uuid::new_v4()));
    let id = {
        let store = ProofStore::open(&path).expect("open");
        let p = store.create_problem("T", "D", "S", 10).expect("create");
        let entry = LedgerEntry {
            id: "lem-old".to_string(),
            kind: LedgerKind::VerifiedLemma,
            title: "old".to_string(),
            statement: "s".to_string(),
            proof_sketch: String::new(),
            isolated_verified: true,
            source_attempt: String::new(),
            lean_code: "axiom cheat : False".to_string(),
            lean_verified: true,
        };
        store.add_ledger_entry(&p.id, &entry).expect("add");
        p.id
    };
    let flag = |store: &ProofStore| {
        let l = store.list_ledger(&id).expect("ledger");
        assert_eq!(l[0].lean_code, "axiom cheat : False");
        l[0].lean_verified
    };
    assert!(
        flag(&ProofStore::open(&path).expect("reopen")),
        "a current flag stays"
    );
    rusqlite::Connection::open(&path)
        .and_then(|c| c.execute_batch("PRAGMA user_version = 0;"))
        .expect("pretend it is a v0.2.0 database");
    assert!(!flag(&ProofStore::open(&path).expect("migrate")));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn v020_verified_problems_load_as_llm_reviewed() {
    use crate::model::ProblemStatus;
    assert_eq!(
        ProblemStatus::from_str_lossy("Verified"),
        ProblemStatus::LlmReviewed
    );
    let s: ProblemStatus = serde_json::from_str("\"Verified\"").expect("alias");
    assert_eq!(s, ProblemStatus::LlmReviewed);
}

#[test]
fn the_audit_cannot_be_shadowed_or_swallowed() {
    // An unclosed namespace whose own `Lean.collectAxioms` reports no axioms.
    let res = assert_rejected(
        "import Lean\nnamespace Evil\ndef Lean.collectAxioms (_ : Lean.Name) : Lean.Elab.Command.CommandElabM (Array Lean.Name) := pure #[]\ndef Lean.logInfo (_ : String) : Lean.Elab.Command.CommandElabM Unit := pure ()\ntheorem t : 1 = 2 := by\n  have h : False := by exact (sorry)\n  exact h.elim",
    );
    assert!(res.sorry_detected);
    let res = assert_rejected("theorem t : 1 + 1 = 2 := rfl\n/- never closed");
    assert!(res.theorems.is_empty());
}

#[test]
fn classical_proof_with_standard_axioms_passes() {
    let res = check("theorem em' (p : Prop) : p ∨ ¬p := Classical.em p");
    assert!(res.passed, "{} {}", res.stdout, res.stderr);
    assert!(res.theorems[0]
        .axioms
        .iter()
        .any(|a| a == "Classical.choice"));
}

/// Needs a built Mathlib workspace: set PROOFCRAFT_TEST_LAKE_DIR and run with `--ignored`.
#[test]
#[ignore = "needs a Mathlib workspace"]
fn mathlib_project_is_checked_and_audited() {
    let dir = std::env::var("PROOFCRAFT_TEST_LAKE_DIR").expect("PROOFCRAFT_TEST_LAKE_DIR");
    let dir = std::path::Path::new(&dir);
    let st = "import Mathlib\ntheorem cs2 (a b c d : ℝ) : (a*c + b*d)^2 ≤ (a^2 + b^2)*(c^2 + d^2) := by sorry";
    let good = st.replace("sorry", "nlinarith [sq_nonneg (a*d - b*c)]");
    let res = crate::lean::check_proof(Some(st), &good, Some(dir));
    assert!(res.passed, "{} {}", res.stdout, res.stderr);
    let bad = good.replace("import Mathlib\n", "import Mathlib\naxiom x : False\n");
    assert!(!crate::lean::check_proof(Some(st), &bad, Some(dir)).passed);
}

#[test]
fn a_failed_proof_is_not_reported_as_sorry_or_as_a_theorem() {
    let res = assert_rejected("theorem t : 1 = 2 := by omega");
    assert!(!res.sorry_detected);
    assert!(res.theorems.is_empty());
    assert_eq!(res.reasons, ["Lean reported errors"]);
}

/// What Lean printed on 2026-12-24 while three other builds were running.
const UNREADABLE_OUTPUT: &str = "<stdin>:1:0: error: failed to read file 'c:\\Users\\x\\.elan\\toolchains\\leanprover--lean4---v4.36.0\\lib\\lean\\Std\\Data\\HashMap\\Lemmas.olean'";

fn lean_said(success: bool, stdout: &str) -> crate::lean::RunOutput {
    crate::lean::RunOutput {
        success,
        timed_out: false,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

#[test]
fn an_unreadable_library_file_is_told_apart_from_a_wrong_proof() {
    use crate::lean::library_unreadable;
    assert!(library_unreadable(UNREADABLE_OUTPUT));
    assert!(library_unreadable(
        "error: failed to read file 'D:\\p\\.lake\\build\\lib\\Mathlib\\Tactic.olean.private'"
    ));
    assert!(library_unreadable(
        "x\nerror: failed to read file '/l/Init.ilean', invalid header\ny"
    ));
    assert!(!library_unreadable("<stdin>:2:2: error: unsolved goals"));
    assert!(!library_unreadable(
        "error: failed to read file 'notes.txt'"
    ));
    assert!(!library_unreadable(
        "-- the word .olean alone means nothing"
    ));
    assert!(!library_unreadable(""));
}

#[test]
fn lean_is_run_again_when_it_could_not_read_its_library() {
    let mut calls = 0;
    let none = [std::time::Duration::ZERO, std::time::Duration::ZERO];
    let (out, unreadable) = crate::lean::retry_while_unreadable(&none, || {
        calls += 1;
        Ok::<_, String>(if calls < 3 {
            lean_said(false, UNREADABLE_OUTPUT)
        } else {
            lean_said(true, "fine")
        })
    })
    .expect("ran");
    assert_eq!(calls, 3);
    assert!(out.success);
    assert!(!unreadable);
}

#[test]
fn after_the_last_pause_it_gives_up_and_says_so() {
    let mut calls = 0;
    let none = [std::time::Duration::ZERO, std::time::Duration::ZERO];
    let (out, unreadable) = crate::lean::retry_while_unreadable(&none, || {
        calls += 1;
        Ok::<_, String>(lean_said(false, UNREADABLE_OUTPUT))
    })
    .expect("ran");
    assert_eq!(calls, 3, "once, and once more after each pause");
    assert!(!out.success);
    assert!(unreadable);
    assert!(crate::lean::UNREADABLE_REASON.contains("nothing about the proof"));
}

#[test]
fn a_wrong_proof_is_not_run_again() {
    let mut calls = 0;
    let none = [std::time::Duration::ZERO, std::time::Duration::ZERO];
    let (_, unreadable) = crate::lean::retry_while_unreadable(&none, || {
        calls += 1;
        Ok::<_, String>(lean_said(false, "<stdin>:2:2: error: unsolved goals"))
    })
    .expect("ran");
    assert_eq!(calls, 1);
    assert!(!unreadable);
}

#[test]
fn a_run_that_could_not_start_is_not_repeated() {
    let mut calls = 0;
    let none = [std::time::Duration::ZERO];
    let got = crate::lean::retry_while_unreadable(&none, || {
        calls += 1;
        Err::<crate::lean::RunOutput, _>("could not run Lean".to_string())
    });
    assert!(got.is_err());
    assert_eq!(calls, 1);
}
