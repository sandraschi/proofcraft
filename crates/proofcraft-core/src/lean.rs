use crate::audit::{self, TheoremReport};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Toolchain used outside Lake projects. A Lake project uses its own `lean-toolchain`.
/// Never call elan's `lean` shim: with the default `stable` channel a new Lean release
/// makes it download a toolchain in the middle of a check.
pub const PINNED_TOOLCHAIN: &str = "leanprover/lean4:v4.36.0";

/// Generous on purpose: loading Lean takes seconds from a warm disk cache, but over a
/// minute on a busy machine right after a restart.
const TIMEOUT: Duration = Duration::from_secs(300);
/// Each Lean process reads hundreds of MB and needs up to 3 GB with Mathlib.
static LEAN_SLOTS: Slots = Slots::new(4);
const MAX_OUTPUT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeanStatus {
    pub available: bool,
    pub version: String,
    pub executable: String,
    /// The toolchain proofcraft is tested with.
    pub pinned_toolchain: String,
    pub pinned_in_use: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LeanCheckResult {
    pub available: bool,
    pub passed: bool,
    pub sorry_detected: bool,
    pub stdout: String,
    pub stderr: String,
    /// Why the file was not accepted, in plain words.
    #[serde(default)]
    pub reasons: Vec<String>,
    /// What was proved, as Lean understood it. Read this before trusting a pass.
    #[serde(default)]
    pub theorems: Vec<TheoremReport>,
    /// True when the proof was compared with a separately supplied statement.
    #[serde(default)]
    pub statement_checked: bool,
}

fn elan_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("ELAN_HOME") {
        return Some(PathBuf::from(dir));
    }
    ["USERPROFILE", "HOME"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|h| PathBuf::from(h).join(".elan"))
        .find(|p| p.is_dir())
}

/// `leanprover/lean4:v4.36.0` is stored as `leanprover--lean4---v4.36.0`.
pub fn toolchain_dir_name(spec: &str) -> String {
    spec.trim().replace('/', "--").replace(':', "---")
}

fn exe_in(toolchain_dir: &Path, tool: &str) -> Option<PathBuf> {
    let p = toolchain_dir
        .join("bin")
        .join(format!("{tool}{}", std::env::consts::EXE_SUFFIX));
    p.is_file().then_some(p)
}

fn installed_exe(spec: &str, tool: &str) -> Option<PathBuf> {
    let dir = elan_home()?
        .join("toolchains")
        .join(toolchain_dir_name(spec));
    exe_in(&dir, tool)
}

fn release_number(dir_name: &str) -> Option<Vec<u32>> {
    dir_name
        .strip_prefix("leanprover--lean4---v")?
        .split('.')
        .map(|n| n.parse().ok())
        .collect()
}

fn newest_installed(tool: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(elan_home()?.join("toolchains")).ok()?;
    entries
        .flatten()
        .filter_map(|e| Some((release_number(&e.file_name().to_string_lossy())?, e.path())))
        .filter_map(|(v, dir)| Some((v, exe_in(&dir, tool)?)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, exe)| exe)
}

fn on_path(tool: &str) -> Option<PathBuf> {
    let elan_bin = elan_home().map(|h| h.join("bin"));
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|d| Some(d) != elan_bin.as_ref())
        .map(|d| d.join(format!("{tool}{}", std::env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file())
}

fn resolve(tool: &str) -> Option<PathBuf> {
    installed_exe(PINNED_TOOLCHAIN, tool)
        .or_else(|| newest_installed(tool))
        .or_else(|| on_path(tool))
}

/// The pinned toolchain if installed, else the newest installed release, else a
/// `lean` on PATH that is not elan's shim.
pub fn resolve_lean_exe() -> Option<PathBuf> {
    resolve("lean")
}

pub fn resolve_lake_exe() -> Option<PathBuf> {
    resolve("lake")
}

fn install_hint(spec: &str) -> String {
    format!("Lean toolchain {spec} is not installed. Run: elan toolchain install {spec}")
}

/// Counting semaphore: at most `max` holders at a time.
pub struct Slots {
    max: usize,
    used: std::sync::Mutex<usize>,
    freed: std::sync::Condvar,
}

pub struct Slot<'a>(&'a Slots);

impl Slots {
    pub const fn new(max: usize) -> Self {
        Self {
            max,
            used: std::sync::Mutex::new(0),
            freed: std::sync::Condvar::new(),
        }
    }

    fn used(&self) -> std::sync::MutexGuard<'_, usize> {
        self.used
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn acquire(&self) -> Slot<'_> {
        let mut used = self
            .freed
            .wait_while(self.used(), |n| *n >= self.max)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *used += 1;
        Slot(self)
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.used() -= 1;
        self.0.freed.notify_one();
    }
}

#[derive(Debug)]
pub struct RunOutput {
    pub success: bool,
    pub timed_out: bool,
    pub stdout: String,
    pub stderr: String,
}

pub(crate) fn kill_tree(child: &mut std::process::Child) {
    let pid = child.id();
    #[cfg(windows)]
    let mut killer = {
        let mut c = Command::new("taskkill");
        prepare_child(&mut c);
        c.args(["/T", "/F", "/PID", &pid.to_string()]);
        c
    };
    #[cfg(not(windows))]
    let mut killer = {
        let mut c = Command::new("kill");
        c.args(["-KILL", "--", &format!("-{pid}")]);
        c
    };
    let _ = killer.stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = child.kill();
}

fn read_capped(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = pipe {
            let _ = p.take(MAX_OUTPUT_BYTES).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    })
}

/// No console window, its own process group (so the whole tree can be killed), and
/// no API keys in the environment of something that runs other people's Lean.
pub(crate) fn prepare_child(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    for key in ["OPENAI_API_KEY", "GEMINI_API_KEY", "ANTHROPIC_API_KEY"] {
        cmd.env_remove(key);
    }
}

/// Runs a command with `input` on stdin and kills its whole process tree at the limit.
pub fn run_with_timeout(
    mut cmd: Command,
    input: &str,
    limit: Duration,
) -> std::io::Result<RunOutput> {
    prepare_child(&mut cmd);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let start = Instant::now();
    let stdout = read_capped(child.stdout.take());
    let stderr = read_capped(child.stderr.take());
    if let Some(mut stdin) = child.stdin.take() {
        let bytes = input.as_bytes().to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        });
    }
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= limit {
            timed_out = true;
            kill_tree(&mut child);
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    Ok(RunOutput {
        success: status.success() && !timed_out,
        timed_out,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

pub fn lean_status() -> LeanStatus {
    let exe = resolve_lean_exe();
    let version = exe.as_ref().and_then(|exe| {
        let mut cmd = Command::new(exe);
        cmd.arg("--version");
        run_with_timeout(cmd, "", Duration::from_secs(20))
            .ok()
            .filter(|o| o.success)
            .map(|o| o.stdout.trim().to_string())
            .filter(|v| !v.is_empty())
    });
    LeanStatus {
        available: version.is_some(),
        version: version.unwrap_or_else(|| "not installed".to_string()),
        pinned_in_use: exe.is_some() && exe == installed_exe(PINNED_TOOLCHAIN, "lean"),
        executable: exe.map(|e| e.display().to_string()).unwrap_or_default(),
        pinned_toolchain: PINNED_TOOLCHAIN.to_string(),
    }
}

pub fn contains_sorry_or_admit(code: &str) -> bool {
    let code = audit::strip_comments(code);
    audit::has_word(&code, "sorry") || audit::has_word(&code, "admit")
}

pub fn extract_lean_block(raw: &str) -> String {
    if let Some(start_idx) = raw.find("```lean") {
        let after = &raw[start_idx + 7..];
        let after_nl = after.strip_prefix('\r').unwrap_or(after);
        let after_nl = after_nl.strip_prefix('\n').unwrap_or(after_nl);
        if let Some(end_idx) = after_nl.find("```") {
            return after_nl[..end_idx].trim().to_string();
        }
    }
    if let Some(start_idx) = raw.find("```") {
        let after = &raw[start_idx + 3..];
        let after_nl = after.strip_prefix('\r').unwrap_or(after);
        let after_nl = after_nl.strip_prefix('\n').unwrap_or(after_nl);
        if let Some(end_idx) = after_nl.find("```") {
            return after_nl[..end_idx].trim().to_string();
        }
    }
    raw.trim().to_string()
}

/// The command that reads a Lean file from stdin.
fn lean_command(project_dir: Option<&Path>) -> std::result::Result<Command, String> {
    lean_invocation(project_dir, &["--stdin"], &["env", "lean", "--stdin"])
}

/// The command that runs Lean's language server.
pub(crate) fn server_command(project_dir: Option<&Path>) -> std::result::Result<Command, String> {
    lean_invocation(project_dir, &["--server"], &["serve"])
}

/// Lean itself with `core_args`, or inside a Lake project its `lake` with `lake_args`.
fn lean_invocation(
    project_dir: Option<&Path>,
    core_args: &[&str],
    lake_args: &[&str],
) -> std::result::Result<Command, String> {
    let project = project_dir
        .filter(|p| p.join("lakefile.lean").is_file() || p.join("lakefile.toml").is_file());
    let Some(dir) = project else {
        let exe = resolve_lean_exe().ok_or_else(|| install_hint(PINNED_TOOLCHAIN))?;
        let mut cmd = Command::new(exe);
        cmd.args(core_args);
        return Ok(cmd);
    };
    let lake = match std::fs::read_to_string(dir.join("lean-toolchain")) {
        Ok(spec) => installed_exe(&spec, "lake").ok_or_else(|| install_hint(spec.trim()))?,
        Err(_) => resolve_lake_exe().ok_or_else(|| install_hint(PINNED_TOOLCHAIN))?,
    };
    let mut cmd = Command::new(&lake);
    // `lake env lean` must find the lean next to this lake, not elan's shim.
    let old_path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = lake
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .chain(std::env::split_paths(&old_path));
    if let Ok(path) = std::env::join_paths(dirs) {
        cmd.env("PATH", path);
    }
    cmd.args(lake_args).current_dir(dir);
    Ok(cmd)
}

/// Lean sometimes cannot read one of its own library files while the machine is very
/// busy (seen on Windows on 2026-12-23 and 2026-12-24; the cause is not known). That
/// says nothing about the proof, so the run is repeated after these pauses.
const UNREADABLE_PAUSES: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(10)];

/// What to tell the user when the retries did not help.
pub(crate) const UNREADABLE_REASON: &str =
    "Lean could not read its own library files, which happens when the computer is very busy. This says nothing about the proof: check again";

/// Lean's output says that a library file could not be read.
pub(crate) fn library_unreadable(output: &str) -> bool {
    output.lines().any(|line| {
        line.split_once("failed to read file '")
            .is_some_and(|(_, rest)| {
                let file = rest.split('\'').next().unwrap_or_default();
                [".olean", ".ilean", ".ir"]
                    .iter()
                    .any(|ext| file.ends_with(ext) || file.contains(&format!("{ext}.")))
            })
    })
}

/// Runs Lean again while it cannot read its library, once per pause. The flag says
/// whether the last run still could not.
pub(crate) fn retry_while_unreadable<E>(
    pauses: &[Duration],
    mut run: impl FnMut() -> std::result::Result<RunOutput, E>,
) -> std::result::Result<(RunOutput, bool), E> {
    let mut pauses = pauses.iter();
    loop {
        let out = run()?;
        let unreadable =
            !out.success && (library_unreadable(&out.stdout) || library_unreadable(&out.stderr));
        if !unreadable {
            return Ok((out, false));
        }
        match pauses.next() {
            Some(pause) => std::thread::sleep(*pause),
            None => return Ok((out, true)),
        }
    }
}

struct Compiled {
    run: RunOutput,
    facts: Option<audit::Facts>,
    /// Lean could not read its library even after the retries.
    unreadable: bool,
}

fn compile_with_audit(
    code: &str,
    project_dir: Option<&Path>,
) -> std::result::Result<Compiled, String> {
    // Wait for a slot first, so that waiting does not count towards the limit.
    let _slot = LEAN_SLOTS.acquire();
    let nonce = audit::new_nonce();
    let (mut run, unreadable) = retry_while_unreadable(&UNREADABLE_PAUSES, || {
        let cmd = lean_command(project_dir)?;
        run_with_timeout(cmd, &audit::with_audit(code, &nonce), TIMEOUT)
            .map_err(|e| format!("could not run Lean: {e}"))
    })?;
    let facts = audit::parse_audit(&run.stdout, &nonce);
    run.stdout = audit::strip_audit_output(&run.stdout, &nonce);
    if run.timed_out {
        run.stderr
            .push_str(&format!("Lean was stopped after {} s", TIMEOUT.as_secs()));
    }
    Ok(Compiled {
        run,
        facts,
        unreadable,
    })
}

pub fn check_lean_snippet(code: &str) -> LeanCheckResult {
    check_proof(None, code, None)
}

pub fn check_lean_in_project(code: &str, project_dir: Option<&Path>) -> LeanCheckResult {
    check_proof(None, code, project_dir)
}

/// Checks a Lean file and audits it. `statement` is the trusted file with the theorem
/// to prove (its proofs may be `sorry`); the candidate must prove exactly that. Without
/// it, a pass only means "these theorems hold", so read `theorems` in the result.
pub fn check_proof(
    statement: Option<&str>,
    code: &str,
    project_dir: Option<&Path>,
) -> LeanCheckResult {
    let mut res = LeanCheckResult {
        sorry_detected: contains_sorry_or_admit(code),
        ..LeanCheckResult::default()
    };
    if let Err(e) = lean_command(project_dir) {
        res.stderr = e.clone();
        res.reasons.push(e);
        return res;
    }
    res.available = true;

    let forbidden = audit::forbidden_additions(statement, code);
    if !forbidden.is_empty() {
        res.reasons.push(format!(
            "not run: a proof may not use {}",
            forbidden.join(", ")
        ));
        return finish(res);
    }

    let baseline = match statement.map(|s| compile_with_audit(s, project_dir)) {
        None => None,
        Some(Ok(Compiled {
            run,
            facts: Some(f),
            ..
        })) if run.success => Some(f),
        Some(Ok(c)) => {
            res.stdout = c.run.stdout;
            res.stderr = c.run.stderr;
            res.reasons.push(if c.unreadable {
                UNREADABLE_REASON.to_string()
            } else {
                "the statement file itself does not compile".to_string()
            });
            return finish(res);
        }
        Some(Err(e)) => {
            res.reasons.push(e);
            return finish(res);
        }
    };

    match compile_with_audit(code, project_dir) {
        Err(e) => res.reasons.push(e),
        Ok(c) => {
            if c.run.timed_out {
                res.reasons.push(c.run.stderr.clone());
            } else if c.unreadable {
                res.reasons.push(UNREADABLE_REASON.to_string());
            } else if !c.run.success {
                res.reasons.push("Lean reported errors".to_string());
            }
            // After an error Lean fills the gap with `sorryAx`, so facts from a failed
            // run would list theorems that were never proved.
            match c.facts.as_ref().filter(|_| c.run.success) {
                Some(facts) => {
                    res.theorems = audit::theorem_reports(facts);
                    res.sorry_detected |= facts
                        .values()
                        .any(|f| f.axioms.iter().any(|a| a == "sorryAx"));
                    res.reasons
                        .extend(audit::violations(baseline.as_ref(), facts));
                    res.statement_checked = baseline.is_some();
                }
                None if c.run.success => res
                    .reasons
                    .push("the acceptance audit did not run on this file".to_string()),
                None => {}
            }
            res.stdout = c.run.stdout;
            res.stderr = c.run.stderr;
        }
    }
    if res.sorry_detected && !res.reasons.iter().any(|r| r.contains("sorry")) {
        res.reasons
            .push("the file contains `sorry` or `admit`".to_string());
    }
    finish(res)
}

fn finish(mut res: LeanCheckResult) -> LeanCheckResult {
    res.passed = res.available && res.reasons.is_empty();
    if !res.reasons.is_empty() {
        if !res.stderr.is_empty() {
            res.stderr.push('\n');
        }
        res.stderr
            .push_str(&format!("rejected: {}", res.reasons.join("; ")));
    }
    res
}
