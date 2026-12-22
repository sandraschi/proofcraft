# The machine-proof chronicle, 2024 to November 2026

What AI systems have done in mathematics, with how far each claim has been
checked. Written for proofcraft users, mathematicians or not. Last updated
2026-12-16.

## How to read the status labels

A result moves through stages. The label says which stage it has reached as of
the date above, not how important it is.

| Label | Meaning |
|---|---|
| **Settled** | Checked by independent experts, or an official competition score. |
| **Lean-checked, review pending** | A Lean proof exists and compiles. Experts have not yet confirmed that the formal statement says what the claim says, or that nothing unusual was assumed. |
| **Claimed** | Announced by the authors. No independent confirmation yet. |
| **Contested** | Experts dispute what was proved, or who should get credit. |

Why "Lean-checked" is not the end of the story: Lean's kernel guarantees that
the proof proves the statement *as written*. Two questions remain for a human.
Does the written statement mean what the headline says? And did the proof use
only the standard foundations (no extra axioms, no environment tricks)?
leanforge-mcp's acceptance audit answers the second question mechanically for
every proof it makes; bringing that audit to proofcraft is planned (see
ROADMAP.md). The first question always needs a person.

## Timeline

### July 2024: olympiad silver, with help

**Settled.** Google DeepMind's AlphaProof and AlphaGeometry 2 scored 28 of 42
at IMO 2024, silver-medal level. Experts first had to translate the problems
into Lean by hand.
Source: https://deepmind.google/discover/blog/ai-achieves-silver-medal-standard-solving-international-mathematical-olympiad-problems/

### July 2025: olympiad gold in plain language

**Settled.** An advanced Gemini Deep Think solved five of six IMO 2025
problems in natural language, 35 points, officially graded as gold standard.
OpenAI announced an unofficial gold the same week.
Source: https://deepmind.google/discover/blog/advanced-version-of-gemini-with-deep-think-officially-achieves-gold-medal-standard-at-the-international-mathematical-olympiad

### December 2025 to February 2026: the Erdős problems start to fall

**Mostly settled, with caveats.** Paul Erdős left about a thousand problems,
tracked in Thomas Bloom's database. DeepMind's Aletheia agent solved some
autonomously (for example #652 and #1051). Terence Tao counted about 100
problems moved to "solved" with AI help since October 2025, most of it a
very fast literature search that found existing solutions, with a few
genuinely new proofs.
Sources: https://arxiv.org/abs/2601.22401,
https://www.quantamagazine.org/why-the-legendary-erdos-problems-are-falling-to-ai-20260803/

### May 2026: AlphaProof Nexus, the architecture leanforge copies

**Settled (published, proofs public).** DeepMind's "Advancing Mathematics
Research with AI-Driven Formal Proof Search" ran agents that alternate a
language model with the Lean checker over 353 open Erdős problems. The full
agent solved 9, every proof formal. A basic agent of the same kind replicated
those 9 at higher cost on the hardest ones. This basic agent is what
leanforge-mcp implements.
Source: https://arxiv.org/abs/2605.22763

### July 2026: a perfect formal olympiad

**Lean-checked, public.** AxiomProver produced formal Lean proofs for all six
IMO 2026 problems, 42 of 42, statements and proofs published. Separately, a
blind-graded test found that open-weight models (DeepSeek V4 Flash) can now
reach the gold line in natural language for cents per problem.
Sources: https://github.com/AxiomMath/IMO2026, https://cline.bot/blog/deepseek-wins-imo-gold-on-12-cents

### September 2026: Navier-Stokes, the first Millennium Problem claim

**Contested.** On 8 September OpenAI announced that an internal system,
about 10,000 parallel agents over several days, proved that the
Navier-Stokes equations can blow up from smooth initial data under a smooth
applied force, with a Lean formalization. One day earlier, Tristan
Buckmaster and Levent Alpöge had posted their own Lean-verified blow-up
proofs for related fluid equations, and a dispute over credit followed.
Experts also debate whether the forced construction settles the Clay problem
as most mathematicians understand it.
Sources: https://openai.com/index/navier-stokes-solution/,
https://rits.shanghai.nyu.edu/ai/openai-navier-stokes-proof-credit-dispute/,
https://www.datacamp.com/blog/openai-navier-stokes-math-problem

### September 2026: AI finds bugs in the checker itself

**Settled.** Lean 4.34.0 fixed three routes to a false proof (two in the
kernel, one in the runtime), found through AI adversarial testing. A checker
is only as good as its kernel, which is why a serious setup keeps its
toolchain current and replays important proofs in independent kernels.
Source: https://lean-lang.org/doc/reference/4.36.0-rc2/releases/v4.34.0/

### October 2026: the 722-manuscript release

**Claimed, partly reviewed.** On 6 October OpenAI published 722 mathematics
manuscripts with Lean formalizations. Among them is a claimed proof that
Landau-Siegel zeros do not exist, a long-standing obstacle in number theory.
Mathematicians have since posted simpler versions; Ben Green's, made in
conversation with an OpenAI model, Tao called particularly elegant.
Sources: https://www.datacamp.com/blog/openai-math-breakthroughs-what-the-latest-results-mean,
https://www.quantamagazine.org/update/168664/

### October 2026: cheap and simple wins

**Claimed (preprints).** A minimal agent whose only tool is a shell solved 12
of 12 Putnam 2025 problems at about $1.28 each (mini-Lean-agent). The h1
harness argued that a fast Lean interface matters more than clever agent
design. On the other side, FrontierMath's open Erdős benchmark found the best
system solved 3% of 68 hard open problems at $300 each. Hard open problems
are still hard.
Sources: https://arxiv.org/abs/2610.17331, https://arxiv.org/abs/2610.35962,
https://arxiv.org/abs/2609.25050

### 20 November 2026: two Riemann Hypothesis announcements on one day

**Lean-checked and certified, journal write-up pending (Alpöge and Claude).
Claimed, key step incomplete (Masullo).** Status as of 16 December 2026.

Alpöge and Claude:

- 20 November: Levent Alpöge, a mathematician at Anthropic, posted a four-page
  note saying that, working with Claude, he believes he has found a proof of
  the Riemann Hypothesis and of the Generalized Riemann Hypothesis for
  Dirichlet L-functions. The note does not contain the proof. He released
  only Lean: 175,187 files, 17,374,215 lines. His stated reason: he had not
  yet mastered the large body of mathematics around the argument and did not
  want to post an enormous unreadable document.
- 21 November: the Lean FRO and the Mathlib Initiative issued a joint
  statement that they had verified the proof, statement and proof, and had
  full confidence in its correctness, with all four of Kevin Buzzard's
  criteria for trusting a Lean proof met.
- 26 November: Andrew Sutherland finished testing two shortened versions, a
  "readable" one of about 300,000 lines and a "compact" one of about 76,000
  lines. The original was more than 200 times longer than it needed to be.
- Late November to December: human-readable accounts appeared, among them a
  117-page reconstruction from Luke Sernau's readable edition and a 79-page
  account for the zeta function (Jimmie Adriazola), and Michael Rubinstein's
  working guide (revised 9 December). As of December no complete account has
  been published in an academic journal, and the Clay prize process has not
  concluded.

Masullo:

- 20 November: Ravi Vakil, president of the American Mathematical Society,
  posted on his own blog, ahead of the planned schedule, a 940-page draft
  proof of the Generalized Riemann Hypothesis by Alessandro Maria Masullo,
  written over about 12 years without AI. Brian Conrad had been checking it
  for months.
- The argument depends on a trace formula equivalent to GRH, and in the
  current draft the proof of that step is incomplete. Problems were reported
  within hours; Vakil acknowledged them and Masullo says the draft is not
  ready for submission. It is unfinished, not disproved.

What this episode teaches about formal proofs: raw machine-written Lean can
be hundreds of times longer than necessary, but length is not where the risk
lies. The kernel checks 17 million lines as mechanically as 76 thousand. The
expensive human work is the rest: confirming that the top-level statement
really is the Riemann Hypothesis, and turning the proof into something people
understand. Proof minimisation and readable reconstruction are now part of
the job.

Sources: https://en.wikipedia.org/wiki/Alp%C3%B6ge's_proof_of_the_Riemann_hypothesis,
https://arxiv.org/abs/2611.38553,
https://github.com/nasqret/riemann-rev,
https://github.com/jimjamzola/RH-Alpoge-Reconstruction,
https://www.math.uwaterloo.ca/~mrubinst/alpoge_claude_grh/zeta-paper_v2.pdf,
https://xenospectrum.com/en/masullo-riemann-proof-draft-release/,
https://www.arpaia.io/files/mathematics/riemann-hypothesis-masullo.pdf,
https://www.effortlessmath.com/blog/riemann-hypothesis-two-proofs/

Disclosure: this chronicle was drafted by Claude, an Anthropic model, and one
of these claims credits Claude. It reports only what the cited sources say and
makes no judgement on correctness.

## What this means for a proofcraft user

1. Competition mathematics is a solved benchmark. A home GPU running an open
   prover model proves many olympiad-style statements; the ladder in
   leanforge-mcp (`docs/BENCHMARK_RESULTS.md`) shows which ones, measured.
2. Open research problems are a different scale: thousands of agents, days of
   compute, hundreds to millions of dollars of inference. The planned
   rack profile (HARDWARE.md) is for groups that have that hardware, not as a promise that a
   laptop will prove the Riemann Hypothesis.
3. The bottleneck is moving from finding proofs to trusting them. Checking
   that a statement means what it should, auditing axioms, replaying in
   independent kernels: this is where the effort should go.
