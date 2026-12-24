//! The live Lean connection, tested against real Lean (pinned toolchain, no Mathlib).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use super::*;
use serde_json::json;
use std::time::{Duration, Instant};

const PROOF: &str =
    "theorem t (p q : Prop) (hp : p) (hq : q) : p ∧ q := by\n  constructor\n  · exact hp\n  · exact hq\n";

fn session() -> LeanSession {
    let mut s = LeanSession::new(None, None);
    s.debounce = Duration::ZERO;
    s
}

fn wait(s: &mut LeanSession, what: &str, done: impl Fn(&LeanSession) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(180) {
        s.poll();
        if done(s) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "timed out waiting for {what}: {:?} {:?}",
        s.state(),
        s.view()
    );
}

fn goal_is(s: &LeanSession, part: &str) -> bool {
    let v = s.view();
    !v.goal_stale
        && v.goals
            .as_ref()
            .is_some_and(|g| g.iter().any(|x| x.contains(part)))
}

fn has_error(s: &LeanSession) -> bool {
    s.view()
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error)
}

fn kill(pid: u32) {
    #[cfg(windows)]
    let _ = std::process::Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .output();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .output();
}

/// The process and the processes it started.
fn family(pid: u32) -> Vec<u32> {
    #[cfg(windows)]
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!("(Get-CimInstance Win32_Process -Filter 'ProcessId={pid} or ParentProcessId={pid}').ProcessId"),
        ])
        .output();
    #[cfg(not(windows))]
    let out = std::process::Command::new("sh")
        .args([
            "-c",
            &format!("kill -0 {pid} 2>/dev/null && echo {pid}; pgrep -P {pid}"),
        ])
        .output();
    String::from_utf8_lossy(&out.expect("list processes").stdout)
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect()
}

fn alive(pids: &[u32]) -> Vec<u32> {
    pids.iter()
        .copied()
        .filter(|p| family(*p).contains(p))
        .collect()
}

#[test]
fn goal_follows_the_cursor() {
    let mut s = session();
    s.set_text(PROOF);
    s.set_cursor(2, 4);
    assert!(s.view().goal_stale);
    wait(&mut s, "first goal", |s| goal_is(s, "⊢ p"));
    s.set_cursor(3, 4);
    wait(&mut s, "second goal", |s| goal_is(s, "⊢ q"));
    s.set_cursor(0, 0);
    wait(&mut s, "no goal outside the proof", |s| {
        !s.view().goal_stale && s.view().goals.is_none()
    });
    wait(&mut s, "check finished", |s| s.view().checking.is_none());
    assert!(!has_error(&s));
}

#[test]
fn an_error_appears_where_it_is_and_goes_when_fixed() {
    let mut s = session();
    s.set_text(&PROOF.replace("exact hq", "exact hp"));
    wait(&mut s, "error", has_error);
    let d = s
        .view()
        .diagnostics
        .iter()
        .find(|d| d.severity == Severity::Error)
        .unwrap()
        .clone();
    // `  · exact hp`: Lean marks the whole step, from `exact` to the end of the line.
    assert_eq!((d.line, d.col, d.end_col), (3, 4, 12), "{d:?}");
    assert!(d.message.to_lowercase().contains("mismatch"), "{d:?}");
    s.set_text(PROOF);
    wait(&mut s, "error gone", |s| {
        s.view().checking.is_none() && !has_error(s)
    });
}

#[test]
fn code_is_not_sent_to_lean_without_permission() {
    let marker = std::env::temp_dir().join(format!("pc_lsp_exec_{}", uuid::Uuid::new_v4()));
    let path = marker.display().to_string().replace('\\', "/");
    let mut s = session();
    s.set_text(&format!("#eval IO.FS.writeFile \"{path}\" \"ran\"\n"));
    s.poll();
    assert_eq!(s.view().blocked_by, ["#eval"]);
    assert!(s.server_pid().is_none(), "Lean must not even be started");
    assert!(!marker.exists());

    s.allow_code();
    wait(&mut s, "code to run after permission", |_| marker.exists());
    assert!(s.view().blocked_by.is_empty());
    let _ = std::fs::remove_file(&marker);
}

#[test]
fn text_that_becomes_dangerous_is_held_back() {
    let mut s = session();
    s.set_text(PROOF);
    s.set_cursor(2, 4);
    wait(&mut s, "goal", |s| goal_is(s, "⊢ p"));
    let marker = std::env::temp_dir().join(format!("pc_lsp_exec_{}", uuid::Uuid::new_v4()));
    let path = marker.display().to_string().replace('\\', "/");
    s.set_text(&format!(
        "{PROOF}run_cmd IO.FS.writeFile \"{path}\" \"ran\"\n"
    ));
    s.poll();
    assert_eq!(s.view().blocked_by, ["run_cmd"]);
    assert!(s.view().goals.is_none() && !s.view().goal_stale);
    std::thread::sleep(Duration::from_secs(2));
    s.poll();
    assert!(!marker.exists());
    // Back to harmless text: Lean is used again.
    s.set_text(PROOF);
    wait(&mut s, "goal again", |s| goal_is(s, "⊢ p"));
}

#[test]
fn ordinary_proof_words_do_not_block() {
    for ok in [
        "axiom a : True",
        "instance : Inhabited Nat := ⟨0⟩",
        "notation \"x\" => 1",
        "set_option maxHeartbeats 1000 in\ntheorem t : True := trivial",
        "#check Nat\n#print axioms Nat.add_comm",
        "-- no sorryAx here",
    ] {
        assert_eq!(
            crate::audit::code_execution(ok),
            Vec::<String>::new(),
            "{ok}"
        );
    }
    for bad in [
        "#eval 1",
        "elab \"x\" : term => pure default",
        "initialize foo : Nat ← pure 1",
        "@[command_elab x] def f := 1",
        "theorem t : 1 = 1 := by native_decide",
    ] {
        assert!(!crate::audit::code_execution(bad).is_empty(), "{bad}");
    }
}

#[test]
fn a_killed_server_is_restarted_once_then_reported() {
    let mut s = session();
    s.set_text(PROOF);
    s.set_cursor(2, 4);
    wait(&mut s, "goal", |s| goal_is(s, "⊢ p"));
    let first = s.server_pid().unwrap();

    kill(first);
    wait(&mut s, "goal marked as old", |s| s.view().goal_stale);
    wait(&mut s, "goal from the new server", |s| goal_is(s, "⊢ p"));
    let second = s.server_pid().unwrap();
    assert_ne!(first, second);

    kill(second);
    wait(&mut s, "report", |s| {
        matches!(s.state(), ServerState::Stopped(_))
    });
    assert!(s.server_pid().is_none());

    s.restart();
    wait(&mut s, "goal after manual restart", |s| goal_is(s, "⊢ p"));
}

#[test]
fn nothing_keeps_running_after_the_session_ends() {
    let mut s = session();
    s.set_text(PROOF);
    s.set_cursor(2, 4);
    wait(&mut s, "goal", |s| goal_is(s, "⊢ p"));
    let pids = family(s.server_pid().unwrap());
    assert!(pids.len() >= 2, "server and file worker expected: {pids:?}");
    drop(s);
    let start = Instant::now();
    while !alive(&pids).is_empty() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(alive(&pids), Vec::<u32>::new());
}

#[test]
fn an_answer_for_an_older_text_or_cursor_is_ignored() {
    let mut s = session();
    let answer = |id: u64| json!({"jsonrpc": "2.0", "id": id, "result": {"goals": ["⊢ old"], "rendered": ""}});
    s.version = 2;
    s.cursor = (1, 0);
    s.view.goal_stale = true;

    s.pending.insert(
        7,
        Pending::Goal {
            version: 1,
            cursor: (1, 0),
        },
    );
    s.handle(&answer(7));
    s.pending.insert(
        8,
        Pending::Goal {
            version: 2,
            cursor: (0, 0),
        },
    );
    s.handle(&answer(8));
    assert!(s.view.goals.is_none() && s.view.goal_stale);

    s.pending.insert(
        9,
        Pending::Goal {
            version: 2,
            cursor: (1, 0),
        },
    );
    s.handle(&answer(9));
    assert_eq!(s.view.goals, Some(vec!["⊢ old".to_string()]));
    assert!(!s.view.goal_stale);
}

#[test]
fn diagnostics_for_an_older_text_are_ignored() {
    let mut s = session();
    s.version = 3;
    s.sent_text = "theorem a : True := x\n".to_string();
    let diag = |version: i64| {
        json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {
            "uri": s.uri.clone(), "version": version,
            "diagnostics": [{"range": {"start": {"line": 0, "character": 20}, "end": {"line": 0, "character": 21}},
                             "severity": 1, "message": "unknown identifier"}]}})
    };
    let (old, current) = (diag(2), diag(3));
    s.handle(&old);
    assert!(s.view.diagnostics.is_empty());
    s.handle(&current);
    assert_eq!(s.view.diagnostics.len(), 1);
}

#[test]
fn columns_count_characters_not_utf16_units() {
    // 𝔸 takes two UTF-16 units.
    let line = "example : 𝔸 = x";
    assert_eq!(to_utf16_col(line, 12), 13);
    assert_eq!(from_utf16_col(line, 13), 12);
    assert_eq!(from_utf16_col(line, 99), line.chars().count());
}

#[test]
fn file_uris_are_escaped() {
    let uri = path_to_uri(std::path::Path::new(if cfg!(windows) {
        r"C:\My Proofs\über.lean"
    } else {
        "/My Proofs/über.lean"
    }));
    assert!(uri.starts_with("file:///"), "{uri}");
    assert!(uri.ends_with("/My%20Proofs/%C3%BCber.lean"), "{uri}");
}

#[test]
fn progress_is_the_share_of_lines_already_checked() {
    let mut s = session();
    s.version = 1;
    s.sent_text = "a\nb\nc\nd\n".to_string();
    let progress = |ranges: serde_json::Value| {
        json!({"jsonrpc": "2.0", "method": "$/lean/fileProgress", "params": {
            "textDocument": {"uri": s.uri.clone(), "version": 1}, "processing": ranges}})
    };
    let (half, done) = (
        progress(
            json!([{"range": {"start": {"line": 2, "character": 0}, "end": {"line": 4, "character": 0}}, "kind": 1}]),
        ),
        progress(json!([])),
    );
    s.handle(&half);
    assert_eq!(s.view.checking, Some(0.5));
    s.handle(&done);
    assert_eq!(s.view.checking, None);
}

/// Needs a built Mathlib workspace: set PROOFCRAFT_TEST_LAKE_DIR and run with `--ignored`.
#[test]
#[ignore = "needs a Mathlib workspace"]
fn goals_in_a_mathlib_project() {
    let dir = std::env::var("PROOFCRAFT_TEST_LAKE_DIR").expect("PROOFCRAFT_TEST_LAKE_DIR");
    let mut s = LeanSession::new(None, Some(std::path::Path::new(&dir)));
    s.debounce = Duration::ZERO;
    s.set_text("import Mathlib\n\ntheorem t (a b : ℝ) (h : a ≤ b) : a ≤ b + 1 := by\n  linarith\n");
    s.set_cursor(3, 2);
    let start = Instant::now();
    while !goal_is(&s, "⊢ a ≤ b + 1") {
        assert!(start.elapsed() < Duration::from_secs(600), "{:?}", s.view());
        s.poll();
        std::thread::sleep(Duration::from_millis(50));
    }
}
