# Hardware profiles: from one gaming GPU to a GPU rack

Status: **Planned**. The measurements below are real (made with leanforge-mcp);
the profiles, hardware detection and compile pool are not in proofcraft yet.

Lean proof search has two engines that must scale together:

- **the prover model** (GPU or unified memory): writes candidate proofs;
- **the Lean checker** (CPU and RAM): compiles every candidate against Mathlib.

Measured on Goliath (Ryzen 24 cores, 64 GB RAM, RTX 4090 24 GB), 2026-11-21:
one Lean compile of a small file that imports Mathlib takes 25 to 45 s and
about 3 GB of RAM; Goedel-Prover-V2-8B (Q8, fully on the GPU) writes about
55 tokens/s, so a typical plan-plus-proof answer (1,000 to 4,000 tokens)
takes 20 to 75 s. The 32B model at Q4 with a 20k context spilled 7 GB to the
CPU and ran at about 3.6 tokens/s: unusable on this card. On a 24 GB card,
model choice is decided by what fits entirely in VRAM, including the context.

Because generation and checking take similar time, the right number of
parallel agents is roughly `min(model streams, compile slots)`, where compile
slots are bounded by RAM (`free RAM / 3 GB`) and cores.

## Profiles

A planned `hw detect` command will read GPU memory, unified memory, RAM and
cores and suggest one of these. Every value is a default you can override.

| Profile | Typical machine | Prover backend | Default model | Agents | Compile slots | Notes |
|---|---|---|---|---|---|---|
| `laptop` | 8 to 16 GB GPU or Apple M-series 32 GB | Ollama / llama.cpp | Goedel-Prover-V2-8B Q4 | 1 | 2 | Hammer pass first; good for exercises and teaching. |
| `workstation` | RTX 4090 / 5090, 24 to 32 GB | Ollama / llama.cpp | Goedel-Prover-V2-8B Q8 | 2 to 4 | 4 to 8 | Goliath. 32B only at short context. |
| `spark` | NVIDIA DGX Spark, 128 GB unified | vLLM or llama.cpp (CUDA) | Goedel-Prover-V2-32B BF16 | 4 to 8 | 6 | Unified memory fits 32B at full precision with long context. The CPU side (20 Arm cores) limits compile slots; pair with a second box for Lean if needed. |
| `studio` | Mac Studio, 192 to 512 GB unified | MLX (mlx-lm server) or llama.cpp Metal | 32B BF16; DeepSeek-Prover-V2-671B Q4 on 512 GB | 2 to 6 | 8 to 16 | Only consumer box that holds a 671B prover. Slow per token; best for hard single problems. |
| `rack` | 4 to 8x H100/H200/B200, university or startup | vLLM (tensor/data parallel), OpenAI-compatible | 32B replicas, or 671B | 32 to 256 | separate CPU pool | Lean checking moves to a worker pool (container per compile, no network). This is the profile for systematic Erdős / Formal Conjectures sweeps. |
| `api` | any machine | OpenAI-compatible or Anthropic API | DeepSeek V4 Flash, frontier models | 4 to 16 | local | Pay per token; hard per-job and daily cost caps are mandatory. |

## Backends

All prover backends speak the OpenAI chat-completions protocol, so one client
covers them: Ollama, llama.cpp `llama-server`, vLLM, SGLang, LM Studio, mlx-lm
`server`, and hosted APIs. Anthropic is a second client. Per backend the
profile records: base URL, model id, context length, `mode` (`whole` for
prover models, `edit` for chat models), price per million tokens (0 for local).

Lesson learned 2026-11-21: serving a prover GGUF through Ollama with its stock
"thinking" template returned empty or degenerate `content`. leanforge-mcp
ships a plain ChatML Modelfile (`benchmarks/ollama/goedel8.Modelfile`) and also
reads a `reasoning` field when present; proofcraft needs both.

## The checking side at scale

- **Compile pool.** One Lean process per compile today. The planned REPL pool
  (Lean kept warm with Mathlib loaded) removes the 25 to 45 s import from every
  turn; on a rack this is the difference between 10 and 1,000 checks a minute.
- **Isolation.** Agent-written Lean can run code at compile time. The
  acceptance audit blocks the known routes, and the rack profile runs every
  compile in a no-network container.
- **Independent kernels.** Results worth publishing are replayed with
  `lake check --paranoid` (Lean 4.35+: lean4lean, nanoda and others). On huge
  archives, like the 2026-11-20 Riemann Hypothesis release, this replay is the
  expensive part and the reason big-memory profiles exist.
