use crate::llm;
use crate::model::{
    AdvisorNote, Attempt, BudgetConfig, LedgerEntry, LedgerKind, ProblemDetail, ProblemStatus,
    ProviderConfig, RoleRouting, RoundReport, Verdict,
};
use crate::store::ProofStore;
use crate::{ProofError, Result};
use uuid::Uuid;

pub fn check_budget_remaining(
    detail: &ProblemDetail,
    budget: &BudgetConfig,
    needed_calls: u32,
) -> Result<()> {
    let cap = detail.problem.max_calls.min(budget.max_calls_per_run);
    if detail.problem.calls_used + needed_calls > cap {
        return Err(ProofError::BudgetExceeded(format!(
            "problem {} used {}/{} calls; round needs {} calls",
            detail.problem.id, detail.problem.calls_used, cap, needed_calls
        )));
    }
    if detail.problem.rounds_completed >= budget.max_rounds_per_run {
        return Err(ProofError::BudgetExceeded(format!(
            "problem {} reached max rounds ({})",
            detail.problem.id, budget.max_rounds_per_run
        )));
    }
    Ok(())
}

pub fn build_prover_briefing(detail: &ProblemDetail, prover_idx: u32) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Problem: {}\nStatement: {}\n\n",
        detail.problem.title, detail.problem.statement
    ));
    out.push_str("Verified Ledger (reusable without re-proving):\n");
    for l in detail
        .ledger
        .iter()
        .filter(|e| e.kind == LedgerKind::VerifiedLemma)
    {
        out.push_str(&format!("- {}: {}\n", l.title, l.statement));
    }
    out.push_str("\nExcluded Dead Ends (do NOT revisit):\n");
    for l in detail
        .ledger
        .iter()
        .filter(|e| e.kind == LedgerKind::DeadEnd)
    {
        out.push_str(&format!("- {}: {}\n", l.title, l.statement));
    }
    if !detail.literature.is_empty() {
        out.push_str("\nGrounded Literature References:\n");
        for r in &detail.literature {
            out.push_str(&format!(
                "- [arXiv:{}] {}: {}\n",
                r.arxiv_id, r.title, r.summary
            ));
        }
    }
    if !detail.advisor_notes.is_empty() {
        out.push_str("\nProcess Advisor Standing Instructions:\n");
        for n in &detail.advisor_notes {
            out.push_str(&format!("- [R{}] {}\n", n.round, n.instruction_delta));
        }
    }
    out.push_str(&format!(
        "\nYou are Prover-{prover_idx}. Produce a rigorous natural-language proof."
    ));
    out
}

/// What a verifier must see: the claim as stated, and the text to judge.
pub fn build_verifier_input(statement: &str, drafts: &str) -> String {
    format!(
        "PROBLEM STATEMENT (the proof must establish exactly this):\n{statement}\n\nDRAFT TO JUDGE:\n{drafts}"
    )
}

pub fn parse_verdict_response(raw: &str) -> (Verdict, String) {
    let mut lines = raw.trim_start().lines();
    let first: String = lines
        .next()
        .unwrap_or("")
        .to_ascii_uppercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words: Vec<&str> = first.split_whitespace().collect();
    // Only a bare PASS counts. "DOES NOT PASS" and "PASS only if ..." are failures.
    let verdict = if matches!(words.as_slice(), ["PASS"] | ["VERDICT", "PASS"]) {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
    let rest: String = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    let objection = if rest.is_empty() {
        raw.trim().to_string()
    } else {
        rest
    };
    (verdict, objection)
}

pub fn execute_round(
    store: &ProofStore,
    provider: &ProviderConfig,
    routing: &RoleRouting,
    budget: &BudgetConfig,
    problem_id: &str,
    num_provers: u32,
) -> Result<RoundReport> {
    let detail = store.get_problem_detail(problem_id)?;
    // Each prover takes 1 summarizer + 1 prover + 1 single verifier, plus 1 comparative verifier + 1 advisor
    let estimated_calls = num_provers * 3 + 2;
    check_budget_remaining(&detail, budget, estimated_calls)?;

    let next_round = detail.problem.rounds_completed + 1;
    let direction_id = detail
        .directions
        .first()
        .map(|d| d.id.clone())
        .unwrap_or_else(|| "dir-default".to_string());

    let mut calls_spent = 0u32;
    let mut round_attempts = Vec::new();
    let use_parallel = !matches!(
        provider.kind,
        crate::model::ProviderKind::Ollama | crate::model::ProviderKind::LmStudio
    ) && num_provers > 1;

    if use_parallel {
        let results: Vec<Result<(Attempt, u32)>> = std::thread::scope(|s| {
            let handles: Vec<_> = (1..=num_provers)
                .map(|idx| {
                    let detail_ref = &detail;
                    let dir_ref = &direction_id;
                    s.spawn(move || {
                        run_single_prover(detail_ref, provider, routing, next_round, idx, dir_ref)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .map_err(|_| ProofError::Provider("prover thread panicked".to_string()))?
                })
                .collect()
        });
        for item in results {
            let (att, c) = item?;
            calls_spent += c;
            round_attempts.push(att);
        }
    } else {
        for idx in 1..=num_provers {
            let (att, c) =
                run_single_prover(&detail, provider, routing, next_round, idx, &direction_id)?;
            calls_spent += c;
            round_attempts.push(att);
        }
    }

    // Comparative verifier across all drafts in this round
    let combined_drafts = round_attempts
        .iter()
        .map(|a| format!("=== {} ===\n{}", a.prover, a.draft_markdown))
        .collect::<Vec<_>>()
        .join("\n\n");
    let comp_raw = llm::complete(
        provider,
        &routing.verifier_model,
        "You are the Comparative Adversarial Verifier. Compare all drafts side-by-side for shared blind spots, and check that they prove the given statement and not a weaker one. First line MUST be exactly PASS or FAIL and nothing else.",
        &build_verifier_input(&detail.problem.statement, &combined_drafts),
    )?;
    calls_spent += 1;
    let (comp_verdict, comp_objection) = parse_verdict_response(&comp_raw);

    let mut llm_reviewed_solution = false;
    let mut lemmas_promoted = 0usize;

    for mut att in round_attempts.drain(..) {
        att.comp_verdict = comp_verdict;
        att.comp_objection = comp_objection.clone();
        if att.single_verdict == Verdict::Pass && att.comp_verdict == Verdict::Pass {
            llm_reviewed_solution = true;
        } else if att.single_verdict == Verdict::Pass {
            // Salvage confirmed fragment into Verified Ledger after isolated check
            let iso_raw = llm::complete(
                provider,
                &routing.verifier_model,
                "Isolated Lemma Auditor: verify whether the core lemma of this draft stands on its own without external assumptions. First line MUST be exactly PASS or FAIL and nothing else.",
                &build_verifier_input(&detail.problem.statement, &att.draft_markdown),
            )?;
            calls_spent += 1;
            let (iso_v, iso_obj) = parse_verdict_response(&iso_raw);
            if iso_v == Verdict::Pass {
                let mut entry = LedgerEntry {
                    id: format!("lem-r{}-{}", next_round, &Uuid::new_v4().to_string()[..6]),
                    kind: LedgerKind::VerifiedLemma,
                    title: format!("R{} Lemma ({})", next_round, att.prover),
                    statement: att.summary.clone(),
                    proof_sketch: iso_obj,
                    isolated_verified: true,
                    source_attempt: att.id.clone(),
                    lean_code: String::new(),
                    lean_verified: false,
                };
                if budget.auto_formalize_lemmas {
                    if let Ok(raw_lean) = llm::complete(
                        provider,
                        &routing.prover_model,
                        "Translate this lemma into self-contained Lean 4 code. State the lemma itself, not a special case. Never use sorry, admit, axiom, instance, notation or #eval.",
                        &format!("{}\n{}", entry.statement, entry.proof_sketch),
                    ) {
                        calls_spent += 1;
                        let code = crate::lean::extract_lean_block(&raw_lean);
                        let pdir = if budget.lake_project_dir.trim().is_empty() {
                            None
                        } else {
                            Some(std::path::Path::new(budget.lake_project_dir.trim()))
                        };
                        let chk = crate::lean::check_lean_in_project(&code, pdir);
                        entry.lean_code = code;
                        entry.lean_verified = chk.passed;
                    }
                }
                store.add_ledger_entry(problem_id, &entry)?;
                lemmas_promoted += 1;
            }
        }
        store.record_attempt(problem_id, &att)?;
    }

    // Process Advisor (no mathematical opinion)
    let advisor_obs = llm::complete(
        provider,
        &routing.advisor_model,
        "You are the Process Advisor. You are FORBIDDEN from having any mathematical opinion or suggesting proof techniques. Output one concise guardrail instruction for future provers/verifiers based on failure modes.",
        &format!("Single & comparative verdict notes:\n{comp_objection}"),
    )?;
    calls_spent += 1;

    let note = AdvisorNote {
        round: next_round,
        observation: format!("Round {next_round} audit completed ({calls_spent} calls)."),
        instruction_delta: advisor_obs.trim().to_string(),
    };
    store.add_advisor_note(problem_id, &note)?;

    let next_status = if llm_reviewed_solution {
        ProblemStatus::LlmReviewed
    } else {
        ProblemStatus::InProgress
    };
    store.update_problem_progress(problem_id, next_status, calls_spent, next_round)?;

    Ok(RoundReport {
        problem_id: problem_id.to_string(),
        round: next_round,
        calls_spent,
        attempts_added: num_provers as usize,
        lemmas_promoted,
        llm_reviewed_solution,
        advisor_delta: note.instruction_delta,
    })
}

fn run_single_prover(
    detail: &ProblemDetail,
    provider: &ProviderConfig,
    routing: &RoleRouting,
    next_round: u32,
    idx: u32,
    direction_id: &str,
) -> Result<(Attempt, u32)> {
    let base_brief = build_prover_briefing(detail, idx);
    let briefing = llm::complete(
        provider,
        &routing.summarizer_model,
        "You are a Cogentic Summarizer. Condense the prior record and ledger into a focused briefing for one independent prover.",
        &base_brief,
    )?;
    let draft = llm::complete(
        provider,
        &routing.prover_model,
        "You are a Cogentic Prover. Write a complete, rigorous mathematical proof. State every assumption explicitly.",
        &briefing,
    )?;
    let single_raw = llm::complete(
        provider,
        &routing.verifier_model,
        "You are an Adversarial Verifier. Assume EVERY step is wrong and EVERY citation is false until justified. A proof of a different or weaker statement is a FAIL. First line MUST be exactly PASS or FAIL and nothing else, followed by your exact objection on the next lines.",
        &build_verifier_input(&detail.problem.statement, &draft),
    )?;
    let (single_verdict, single_objection) = parse_verdict_response(&single_raw);
    let attempt = Attempt {
        id: format!(
            "att-r{}-p{}-{}",
            next_round,
            idx,
            &Uuid::new_v4().to_string()[..6]
        ),
        round: next_round,
        prover: format!("Prover-{idx}"),
        direction_id: direction_id.to_string(),
        method: format!("Round {next_round} autonomous direction"),
        summary: draft.lines().take(2).collect::<Vec<_>>().join(" "),
        draft_markdown: draft,
        single_verdict,
        single_objection,
        comp_verdict: Verdict::Pending,
        comp_objection: String::new(),
    };
    Ok((attempt, 3))
}
