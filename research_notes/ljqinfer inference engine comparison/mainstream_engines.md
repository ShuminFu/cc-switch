# Mainstream general-purpose LLM inference engines (late 2026) as the baseline for ljqinfer

Research date: 2026-11-29. Access note: in this session only `github.com` pages could be fetched in full. `vllm.ai`, `recipes.vllm.ai`, `docs.sglang.io`, `lmsys.org`, `runtimewire.com`, `forum.level1techs.com` were blocked by the network allowlist, so facts from those sites come from search-result summaries and are marked **[snippet]**. Facts read in full from GitHub pages are marked **[read]**. Items marked **[prior knowledge]** come from the researcher's memory of primary sources (pre-June-2026) and were not re-fetched.

ljqinfer reference numbers (from its own README, **[read]**), to compare against throughout — [ljqinfer README](https://github.com/lsdefine/ljqinfer):

| Model | Hardware | Prefill tok/s | B1 ms/step | B4 ms/step | Decode tok/s |
|---|---|---|---|---|---|
| GLM-5.2 | 8xA100 | — | 43.17 | 110.12 | 42 |
| DeepSeek-V4-Flash | 8xA100 | 8,018 | 25.80 | 45.01 | 125 |
| Qwen3.8-27B | 4xA800 | 5,696 | 23.74 | 40.43 | 160 |
| Qwen3.8-27B | 4x910B3 | 7,031 | 28.29 | 45.09 | 160 |
| GLM-5.3 | 8xA100 | 5,583 | 43.73 | 96.00 | 70 |
| DeepSeek-V4.1-Flash | 8xA100 | 12,500 | 16.14 | 29.93 | 191 |
| DeepSeek-V4.1-Flash | 8x910B3 | 8,707 | 35.08 | 75.03 | 114 |

Caveats stated by ljqinfer itself: rows are not directly comparable (different context lengths/tests per instance); "Estimated TPS = 1000 / step time (ms) x (1 + mean accepted drafts per step)", i.e. a "step" is one speculative verify step, not one token; some decode figures are estimates; measured short-generation runs for DeepSeek-V4.1 on A100 reach 373.69–375.03 tok/s. The README contains **no comparison against vLLM/SGLang or any other engine**.

---

## 1. How does each engine work (architecture, scheduler, kernels, TP, quantization, speculative decoding)?

### Takeaway
By late 2026 the field has consolidated: vLLM and SGLang (both Python/PyTorch orchestration around compiled CUDA kernels, CUDA-graph replay, continuous batching) are the only engines that get day-0 support and vendor-grade kernel work for the frontier MoE models; TGI is archived, TensorRT-LLM has dropped its TensorRT engine backend for PyTorch, and llama.cpp/ExLlamaV3/MLC/LMDeploy/MAX/Aphrodite are niche for this model class. Notably, vLLM itself now ships *per-model, per-architecture* kernel packages (e.g. `vllm/models/deepseek_v41/` with SM80 CuTe-DSL kernels and custom all-reduce) — the general engines are converging toward what ljqinfer does.

### Cited Findings

**vLLM**
- Core design: PagedAttention (KV cache in fixed-size blocks, OS-paging style) plus continuous batching, Python/PyTorch engine — [PagedAttention paper, SOSP'23](https://arxiv.org/abs/2309.06180) **[prior knowledge]**.
- CPU-side overhead was identified by the vLLM team itself as the limiter: "CPU overhead from vLLM's scheduler and input preparation was leading to GPU underutilization"; output processing (detokenization, string matching) grew with batch size; v0.6.0 added multi-step scheduling and async output processing to amortize it (2024, older data) — [vLLM v0.6.0 perf blog](https://blog.vllm.ai/2024/09/05/perf-update.html) **[snippet]**.
- 2026 DeepSeek-V4.1-Flash work: "1.9x faster at low concurrency and 5.3x the throughput at 150 TPS per user on SemiAnalysis AgentX" three weeks after day 0; gains attributed to SWA bounded replay, CUDA graphs, DeepSeek's new kernels (DeepGEMM sparse-indexer and fused GEMM kernels, "MegaAttention with NVFP4 KV", "Mega-mHC", "Mega-Gate", "DeepSelect") and vLLM kernel fusions; kernel integration tracked in vLLM issue #57448 — [vLLM blog 2026-10-07](https://vllm.ai/blog/2026-10-07-deepseek-v41-flash), [vLLM on X](https://x.com/vllm_project/status/2107934535749140841), [AlphaSignal summary](https://alphasignal.ai/news/vllm-doubles-deepseek-v4-1-flash-speed-with-5x-gains-under-heavy-agent-workloads) **[snippet]**.
- Model-specific SM80/SM90 package merged 2026-11-16 (PR #66497, opened 2026-11-09, force-merged with 134/136 checks): under `vllm/models/deepseek_v41/` it adds CuTe-DSL kernels using SM80 instructions only — sparse MLA, an MXFP4 indexer with decode top-k, cache codecs, an MXFP8 decode GEMV, mHC boundary and prefill projection on tensor cores — plus "a two-shot Lamport all-reduce, fused with the mHC boundary and the MoE finalize" and Lamport all-gathers for the indexer row split and logits/Engram columns; attention-metadata builds recorded as CUDA graphs; DSpark's fused Markov loop on by default. On SM90, routed experts default to "Humming" (W4A8) with Marlin optional (`--moe-backend marlin`) — [vLLM PR #66497](https://github.com/vllm-project/vllm/pull/66497) **[read, first 100k chars of page]**.
- Speculative decoding methods visible in 2026 recipes/issues: `mtp` (`--speculative-config '{"method":"mtp","num_speculative_tokens":3}'`), `dspark` (DeepSeek's 3-stage drafter shipped in the checkpoint, n=5 default), DFlash2 block-diffusion drafters via a PR — [vLLM DeepSeek-V4-Flash recipe](https://recipes.vllm.ai/deepseek-ai/DeepSeek-V4-Flash) **[snippet]**, [vLLM issue #57144](https://github.com/vllm-project/vllm/issues/57144) **[read]**, [z-lab/Qwen3.8-27B-DFlash2 model card](https://huggingface.co/z-lab/Qwen3.8-27B-DFlash2) **[snippet]**.
- Parallelism modes used for these models: TP8, TP+EP (expert parallel), TP4xDP2, disaggregated prefill/decode (e.g. 4-prefill/1-decode on 24 B300 for GLM-5.2) — [vLLM GLM-5.2 B300 blog](https://vllm.ai/blog/2026-07-23-glm-5.2-nvfp4-b300-pd) **[snippet]**, [Tokha233 repo](https://github.com/Tokha233/deepseek-v4.1-flash-a100-turbo) **[read]**.
- Launch flags seen in working configs show the generic knobs a user must tune: `--compilation-config cudagraph_mode=PIECEWISE`, `--disable-custom-all-reduce`, `NCCL_P2P_DISABLE=1`, `--kv-cache-dtype fp8_ds_mla`, `--max-num-batched-tokens`, `VLLM_USE_DEEP_GEMM=0`, `VLLM_USE_V2_MODEL_RUNNER=1` — [vLLM issue #40851](https://github.com/vllm-project/vllm/issues/40851), [vLLM issue #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.

**SGLang**
- Core design: RadixAttention (KV cache indexed in a radix tree for automatic prefix reuse) and a "zero-overhead" scheduler that overlaps CPU batch preparation for step t+1 with the GPU forward of step t; attention kernels from FlashInfer plus Triton kernels — [SGLang paper](https://arxiv.org/abs/2312.07104) **[prior knowledge]**, [FlashInfer paper](https://arxiv.org/abs/2501.01005) **[prior knowledge]**, [LLM Stack book chapter](https://prakashkagitha.github.io/llm-stack-book/07-inference-serving/04-sglang-radixattention.html) **[snippet, secondary]**.
- DeepSeek-V4.1-Flash kernel work: batch-1 decode went from 35 tok/s (first working build) to 203 tok/s plain decode to 873 tok/s on 4xGB300, using MXFP8 GEMM, small-operator fusion, single-pass mHC overlap, DSpark verify, MoE/indexer/"C2 verify" kernels, and moving MoE from EP4 to TP4 with expert intermediate dim padded 576→640 (≈2.2% gain). The 873 figure uses attention TP4 + MoE TP4, 4,096 **random** input tokens, 1,024 output, **simulated accept length fixed at 5.5** — [SGLang blog](https://www.sglang.io/blog/deepseek-v4.1-flash-kernel-optimization) **[snippet]**; a third-party analysis calls the two engines' headline numbers non-comparable and best-case — [matthewswong.com](https://www.matthewswong.com/en/blog/deepseek-v4-1-flash-serving-vllm-vs-sglang/) **[snippet]**.
- A user disputed a related cookbook figure (781 tok/s/user), saying the repro script uses random token IDs and real performance is 200–300 tok/s — [Digg aggregation](https://digg.com/ai/jct4t672) **[snippet, secondary aggregator, unverified]**.
- SGLang "low-latency mode": 671.2 → 928.4 tok/s on one GB300 session (1.38x); results focus on low concurrency and show no large-batch advantage — [AlphaSignal](https://alphasignal.ai/news/sglang-s-low-latency-mode-boosts-deepseek-v4-1-flash-speed-by-1-56x-on-amd) **[snippet]**.
- SGLang speculative flags for GLM-5.3 MTP: `--speculative-algorithm EAGLE --speculative-num-steps 5 --speculative-eagle-topk 1 --speculative-num-draft-tokens 6`; quantization scheme for the FP8 checkpoint is W8A8 (e4m3 activations per 128 columns, 128x128 weight scales) — [glm-vx issue #29](https://github.com/vx-lang/glm-vx/issues/29) **[read; third-party repo measuring SGLang 0.5.22]**.
- SGLang common DSv4 flags: `--tp-size 4 --ep-size 4`, `--kv-cache-dtype fp8_e4m3`, `--moe-runner-backend flashinfer_mxfp4`, `--disable-custom-all-reduce`; prefill CUDA graph is auto-disabled for DeepSeek-V4 — [SGLang issue #33422](https://github.com/sgl-project/sglang/issues/33422) **[read]**.
- Hopper has no FP4 hardware, so on H100 SGLang requires its own FP8 re-quantized release (`sgl-project/DeepSeek-V4-Flash-FP8`), TP=8 — [SGLang DeepSeek-V4 cookbook](https://docs.sglang.io/cookbook/autoregressive/DeepSeek/DeepSeek-V4) **[snippet]**.

**Hugging Face TGI**
- README: "text-generation-inference is now in maintenance mode"; repository archived (read-only) on 2026-03-21; recommends vLLM, SGLang, llama.cpp and MLX. Architecture: Rust router + Python model server over gRPC; features: continuous batching, bitsandbytes/GPTQ/EETQ/AWQ/Marlin/fp8 quantization, guidance/JSON constraints, speculative decoding ("~2x lower latency"), tensor parallelism. Last version referenced 3.3.5 — [TGI repo](https://github.com/huggingface/text-generation-inference) **[read]**.

**NVIDIA TensorRT-LLM / NIM / Dynamo**
- TensorRT-LLM v1.3.0 reported stable 2026-11-20 with PyTorch as the only backend (legacy TensorRT engine backend removed); adds DSpark, DFlash, Suffix-Automaton and PARD drafters, EAGLE3 dynamic trees, acceptance-rate-based auto-disable; claims native DeepSeek-V3/V4/R1 support — [dev.to write-up of 1.3.0](https://dev.to/wolfsea2357/tensorrt-llm-130-is-final-after-30-release-candidates-the-13-breaking-changes-to-audit-before-57nm) **[snippet, third-party]**; official notes at [TensorRT-LLM release notes](https://nvidia.github.io/TensorRT-LLM/release-notes.html) (not read).
- Dynamo is an orchestration layer (prefill/decode disaggregation, KV-cache-aware routing) over vLLM/SGLang/TRT-LLM backends; its DeepSeek-V4-Flash recipes target only 4xB200 aggregated, 12xB200 disaggregated, 4xH200 aggregated, 28xH200 disaggregated (NVFP4 checkpoint on B200, public checkpoint on H200) — no A100/H100 — [Dynamo recipe](https://docs.nvidia.com/dynamo/recipes/deepseek-v4-flash.md) **[snippet]**.
- NIM model card for DeepSeek-V4.1-Flash lists H200 as test hardware — [build.nvidia.com model card](https://build.nvidia.com/deepseek-ai/deepseek-v4.1-flash/modelcard) **[snippet]**.

**ExLlamaV3**
- Inference + quantization library for consumer GPUs: EXL3 format (streamlined QTIP, on-the-fly Hessians, fused Viterbi kernel), 2–8 bit KV-cache quantization, "flexible tensor-parallel and expert-parallel inference for consumer hardware setups", continuous dynamic batching, speculative decoding, CPU offload for large MoE (AVX2/AVX512); served via TabbyAPI. Supported list includes GLM 4.x/5.x, Qwen 2/3/3.5, DeepSeek V3 (no DeepSeek V4/V4.1 listed) — [ExLlamaV3 repo](https://github.com/turboderp-org/exllamav3) **[read]**.

**LMDeploy, MLC-LLM, MAX, Aphrodite, llama.cpp/ollama**
- LMDeploy: two engines, TurboMind (C++/CUDA) and a PyTorch engine; tensor parallel since 2023; README claims up to 1.8x vLLM request throughput (vendor claim, old) — [LMDeploy on PyPI](https://pypi.org/project/lmdeploy) **[snippet]**.
- Aphrodite is a vLLM-derived engine (roundups list v0.21.0, 2026-05-02, AGPL-3.0); MLC-LLM is a TVM-compiler-based cross-platform engine; MAX is Modular's serving framework with its own kernel stack — [awesome-inference-engines](https://github.com/bradlishman/awesome-inference-engines), [builderai.tools 2026 survey](https://builderai.tools/blog/state-of-open-source-llm-inference-engines-2026) **[snippet, third-party roundups; low confidence]**.
- llama.cpp: C/C++ GGUF runtime for CPU/Apple/GPU, positioned for single-user/local; one roundup notes it re-processes whole prompts on hybrid models and degrades past a few users — [winder.ai comparison](https://winder.ai/vllm-vs-ollama-vs-sglang-llm-inference-comparison/) **[snippet]**. A DeepSeek-V4-Flash llama.cpp-based run on a single DGX Spark/GX10 exists — [NVIDIA forum](https://forums.developer.nvidia.com/t/deepseek-v4-flash-bringing-frontier-ai-to-the-home/370416) **[snippet]**.

**Newer/specialized engines (2025–2026)**
- "DeepInfer": named in vLLM and LMSYS blog titles as the reference engine vLLM "matches" for DeepSeek-V4.1-Flash — [vLLM blog 2026-10-23](https://vllm.ai/blog/2026-10-23-deepseek-v41-flash-pd-wide-ep), [LMSYS blog 2026-10-24](https://www.lmsys.org/blog/2026-10-24-dsv41-deepinfer) **[titles only; content not read]**.
- glm-vx (vx-lang): another per-model specialized engine targeting "Beat SGLang at batch 1: GLM-5.3 FP8 on 8x H200" — on the same node it measured itself at TPOT 8.52 ms (W1) vs SGLang 9.10 ms without MTP, but TTFT 626 ms vs 89 ms and W3 TTFT 114.1 s vs 2.51 s — [glm-vx issue #29](https://github.com/vx-lang/glm-vx/issues/29) **[read]**.
- Community vLLM forks for old hardware: `wtdcode/vllm-backport` (SM80/SM86/SM89 images), 1Cat-vLLM (SM70), Tokha233 "a100-turbo", shi3z "deepseekv4.1-A100-custom" — [vLLM issue #40851](https://github.com/vllm-project/vllm/issues/40851) **[read]**, [1Cat-vLLM issue #597](https://github.com/1CatAI/1Cat-vLLM/issues/597) **[snippet]**.

### Inferences
- For the four ljqinfer target models, the practical baseline is vLLM (upstream or backport fork) and SGLang only. No evidence was found that TGI, llama.cpp, ExLlamaV3, MLC, LMDeploy, MAX or Aphrodite can serve DeepSeek-V4/V4.1-Flash or GLM-5.3 on multi-A100 at competitive speed.
- General engines no longer rely purely on generic kernels for flagship models: both vLLM and SGLang now hand-write model-specific fused kernels and custom collectives. The remaining structural differences versus a per-(model, hardware) engine are (a) the Python scheduler/serving loop, (b) feature generality (prefix cache, multi-tenant batching, 1M context, multimodal) that constrains the hot path, and (c) hardware-coverage lag (A100 support arrived ~2 months after release for V4.1).

### Gaps
- Could not read vLLM/SGLang official blogs or docs in full (network allowlist); details on FlashInfer JIT, CUDA-graph capture granularity and SGLang's custom all-reduce in 2026 are unverified.
- No sourced 2026 architecture detail for MLC-LLM, MAX, LMDeploy, Aphrodite, llama.cpp multi-GPU (layer split vs. tensor parallel) or ollama; no evidence either way that they support DSv4/GLM-5.3.
- What "DeepInfer" is (presumably DeepSeek's in-house engine) was not confirmed.

---

## 2. Published performance for the exact ljqinfer models on general engines

### Takeaway
On the same class of hardware (8xA100/A800), upstream/community vLLM is **not** slower than ljqinfer's headline numbers once speculative decoding is on: self-reported vLLM runs for DeepSeek-V4.1-Flash on 8xA100 show 69 tok/s plain (TPOT 14.4–14.5 ms) and 156–203 tok/s single-stream with DSpark n=5, and the merged PR #66497 reports median TPOT 2.82 ms / 320 P90 tok/s-per-user at concurrency 1 (synthetic acceptance) — versus ljqinfer's 191 tok/s headline (16.14 ms/step, 374 tok/s measured short-generation). Clear ljqinfer wins on available evidence are more likely for GLM-5.3 on A100 (general engines barely run it on SM80) and for DeepSeek-V4-Flash prefill; all numbers are self-reported and workload-dependent.

### Cited Findings

**DeepSeek-V4.1-Flash (552B-parameter MoE, 1M context — [Docker Hub card](https://hub.docker.com/r/ai/deepseek-v4.1-flash) [snippet]) on 8xA100 / A800**

| Source | Hardware | Config | Workload | Result |
|---|---|---|---|---|
| [vLLM #57144](https://github.com/vllm-project/vllm/issues/57144) (zenglanmu, Oct 20) **[read]** | 8xA100-SXM4-80GB, power-limited dev box (~585 MHz clocks) | TP8+EP, released FP8/FP4 checkpoint, CUDA graphs, no spec | 2k in/256 out, c1 | 60.4 out tok/s, TTFT 0.55 s, TPOT 14.5 ms |
| same | same | no spec | 16k in/256 out, c1 | 69.0 tok/s, TTFT 4.3 s, TPOT 14.4 ms |
| same | same | no spec | 130k in/200 out, c1 | TTFT ~35 s, TPOT ~45 ms |
| same | same | DSpark n=5, greedy | 2k, c1 | 176.2 tok/s, TPOT 5.7 ms (2.5x) |
| same | same | DSpark n=5, greedy | 16k, c1 | 166.5 tok/s, TPOT 6.0 ms (2.4x) |
| same | same | DSpark n=5, temp 1.0 | 2k / 16k, c1 | TPOT 8.4 / 9.4 ms (~1.7x / ~1.5x) |
| same | same | DSpark n=5 | 16k, c4 | 249.7 wall tok/s, TPOT 10.1 ms |
| [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) (zenglanmu, Nov 13, with PR #66497) **[read]** | 8xA100-SXM4-80GB | DSpark n=5 | c1, 2k / 16k | 156→192 / 153→203 tok/s |
| [vLLM PR #66497](https://github.com/vllm-project/vllm/pull/66497) **[read]** | 8xA100 | TP8, DSpark 5 drafts, max-num-seqs 32, AgentX, **synthetic accept length 3.51**, 57 min | c1 / c4 / c8 / c16 / c32 | P90 tok/s/user 320.0 / 261.1 / 193.6 / 119.5 / 58.9; tok/s/GPU 2,507 / 4,005 / 6,920 / 12,273 / 22,284; median TPOT at c1 = 2.82 ms |
| same | 8xH100 | same, Humming W4A8 experts | c1 … c32 | 488.8 P90 tok/s/user at c1 (526.0 with Marlin), median TPOT 1.97 ms; 77.5 at c32; InferenceX H100 vLLM line: 323.6 at c1 |
| [Tokha233 a100-turbo](https://github.com/Tokha233/deepseek-v4.1-flash-a100-turbo) **[read]** | 8xA800-SXM4-80GB | vllm-backport, TP4xDP2, EP8, FP4 Marlin experts, FP8 MLA KV, DSpark5, 1M ctx | 78–90 tok in, 1,024 out | C1 115.0; C8 635; C32 1,459; C128 3,040 tok/s (saturated) |
| same | same | long-history replay 20k–74k in | C128 | 1,918–1,973 tok/s |

- Acceptance: DSpark accept ≈0.48/draft token greedy, 0.25–0.27 under sampling; mean accepted length 3.3–3.9 at n=5; Claude-Code-style traffic 25.5% at n=5 — [vLLM #57144](https://github.com/vllm-project/vllm/issues/57144), [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.
- Prefill/TTFT on 8xA100 (vLLM): real 2k ≈149 ms; real 16k ≈427 ms; random 16k ≈2.1 s; random 128k ≈18.9 s (≈6.8k tok/s implied, researcher arithmetic); 111k cold 36.6 s (≈3.0k tok/s implied, power-limited box); 65k prompt 19.0 s cold → 0.45 s with prefix cache; 1,000,027-token prompt ≈357 s (≈2.8k tok/s implied) — same two issues **[read]**.
- Outliers: apxml reports ~3.03 tok/s decode on 8xA100 and attributes it to dequantization overhead (conflicts with every other source; treat as unreliable) — [apxml](https://apxml.com/posts/deepseek-v4-1-flash-gpu-requirements-a100) **[snippet]**. shi3z reports "33 → 673 tok/s" on A100 with ≈165 tok/s single-stream, ≈1,000 tok/s parallel; repo shows 4-GPU pipeline-parallel ≈52.7 tok/s single-stream coding — [note.com](https://note.com/shi3zblog/n/nd5fc5341b342?hl=en), [shi3z repo](https://github.com/shi3z/deepseekv4.1-A100-custom) **[snippet; internally inconsistent]**.
- Other hardware: SGLang on 4xRTX Pro 6000: 102.0 tok/s per-request decode, 191.9 tok/s batch rate — [Level1Techs](https://forum.level1techs.com/t/llm-inference-workstation-4x-rtx6000-blackwell-pro-max-q-384gb-vram-threadripper-pro-7985wx-wrx90e-sage-se-512gb-ram-1700w/252181/15) **[snippet]**; SGLang 4 GPUs TP4/EP4 DSPARK k=6: ~122 tok/s single-stream, 468 tok/s at c8, cold prefill ≈5,982 tok/s on a 4.7k prompt; ~36 tok/s with DSPARK off (8-GPU layout) — [SGLang #33422](https://github.com/sgl-project/sglang/issues/33422) **[read]**.

**DeepSeek-V4-Flash (284B MoE, 13B active — [Spheron](https://www.spheron.network/blog/deploy-deepseek-v4-flash-gpu-cloud/) [snippet]) on A100/A800**

| Source | Hardware | Config | Result |
|---|---|---|---|
| [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) (thomaslwang, Jul 31–Aug 2) **[read]** | 8xA800 80GB PCIe | TP8, CUDA graphs, fp8 KV | 40.6 tok/s c1; 40 → 83–104 with DSpark n=4; batch-8 ≈115 tok/s aggregate |
| same (haosdent, Aug 1) | not stated | `dsv4-flash-a100` branch | 85.6 tok/s c1 (170 with DSpark n=5); ≈1.2k tok/s aggregate |
| [vLLM #40851](https://github.com/vllm-project/vllm/issues/40851) (snailwei, Aug 11) **[read]** | 4xA100 80GB | backport fork, TP4, DSpark 5, PIECEWISE cudagraph | ≈50 tok/s decode (unclear if per-request); ≈625.7 tok/s prompt throughput |
| same (natema) | 8xA40 48GB (sm86) | TP8 | ≈20 tok/s wall-clock |
| same (hauck-jvsh) | 10xA5000 | PP=5, TP=2 | ≈7,000 tok/s prompt, ≈50 tok/s generation |
| [1Cat-vLLM #597](https://github.com/1CatAI/1Cat-vLLM/issues/597) **[snippet]** | SM70 | fork | 16 tok/s vs documented 65–73 |

- Other hardware: third-party "SGLang on H100x8: ~16,200 aggregate tok/s (batched)" within 72 h of release, ballpark only — [1011-a report](https://1011-a.github.io/reports/deepseek-v4/self-hosting/) **[snippet]**; Lambda B200, 32 concurrent: 1,469 output tok/s (native FP4+FP8) — [Lambda](https://lambda.ai/inference-models/deepseek-ai/deepseek-v4-flash) **[snippet]**; vLLM on 2xGH200 median ≈156 tok/s, SGLang far slower there due to poor draft acceptance — [dnhkng blog](https://dnhkng.github.io/posts/gh200-benchmarking-part-4-dsv4-released/) **[snippet]**.
- Prefill on 4xRTX Pro 6000 (V4-Flash-0731, prefill-only): vLLM 0.25.1 8,171 tok/s (9x90K) / 7,150 (1x238K); SGLang 0.5.22 8,983 / 7,728, up to 11,756 with DP attention + EP4; per-chunk rate falls from ~9.8K to ~6.7K tok/s across a 238K request; a "12.5K tok/s at 256K" vLLM claim did not reproduce — [SGLang #33422](https://github.com/sgl-project/sglang/issues/33422) **[read]**.

**GLM-5.3 (744B MoE, 40B active — [rohitghumare guide](https://rohitghumare.com/guides/glm-5-3/) [snippet]) / GLM-5.2**

- SGLang 0.5.22, 8xH200, `--tp 8`, FP8 checkpoint, median of 3 rounds (run 2026-11-21): W1 (1000 in/1000 out) TPOT 9.10 ms without MTP (≈110 tok/s) and 2.19 ms with MTP (≈457 tok/s), TTFT 89.0/96.8 ms; ShareGPT TPOT 8.94 ms → 3.86 ms with MTP (≈259 tok/s); W3 (32,768 in/256 out) TPOT 9.36 → 2.27 ms, TTFT 2.51 s (≈13k tok/s prefill implied). SGLang's own earlier published figure: TPOT 7.54 ms (118 tok/s) at c1 with MTP — [glm-vx issue #29](https://github.com/vx-lang/glm-vx/issues/29) **[read; tok/s are arithmetic from TPOT]**.
- vLLM GLM-5.3 recipe: FP8 on 8xH200 with MTP, five draft tokens; targets B300, H200, MI325X/MI350X, GB300, Ascend — no A100/H100 — [vLLM GLM-5.3 recipe](https://recipes.vllm.ai/zai-org/GLM-5.3) **[snippet]**.
- vLLM GLM-5.2 recipe: 8xH200, TP8, FP8, MTP extended 3→5 draft tokens, "tps up to 70+ for single request" (hardware for that phrase not stated in snippet) — [vLLM GLM-5.2 recipe](https://recipes.vllm.ai/zai-org/GLM-5.2) **[snippet]**. Lambda, 8xB200, 8192 in/2048 out, 32 concurrent: ≈1,454 output tok/s (≈45 tok/s/user) — [Lambda GLM-5.2](https://lambda.ai/inference-models/zai-org/glm-5.2) **[snippet]**.
- A100: only GLM-5.3-**Flash** data found — 4xA100, TP4+EP4, 262k ctx, DFlash2 n=8: single-stream p50 ≈95 tok/s (peak 246), ≈360 tok/s at 5 streams, 29.2% draft acceptance (ogidog, Oct 23); separately "GLM sparse indexer still hard-requires DeepGEMM on SM80, with no Triton fallback, so GLM-5.3-Flash fails to load on the `dsv4-ampere` build" — [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.
- Community H200 TP4 modified (uncensored FP8) GLM-5.3-Flash: 163 tok/s single-stream, 211 with MTP — [HF dealignai card](https://huggingface.co/dealignai/GLM-5.3-Flash-UNCENSORED-FP8) **[snippet; not a clean baseline]**.

**Qwen3.8-27B**

- 1xH100 PCIe, vLLM 0.28/0.29, single-stream greedy, median n=5: 136.9 tok/s → 249.7 with DFlash2 W4A16 block drafter (+82%), 316.3 with TP=2 — [HammGsm repo](https://github.com/HammGsm/qwen38-27b-dflash2-h100) **[snippet]**.
- A100 (engine SGLang, precision unstated): baseline ≈28.9 tok/s → ≈59.1 with DFlash 2 — [MindStudio blog](https://www.mindstudio.ai/blog/dflash-2-speculative-decoding-qwen) **[snippet; third-party, low confidence]**.
- 1xRTX 3090 24 GB, vLLM with patches + requant: 127 tok/s single-user, ≈1,035 tok/s at 64 concurrent — [HyperQwen](https://github.com/syv-ai/HyperQwen) **[snippet]**. DGX Spark: ≈28 tok/s (NVFP4+MTP); FP8 7.88 → 58.5 tok/s "from decode strategy alone" — [EmanueleMeazzo repo](https://github.com/EmanueleMeazzo/qwen3.8-27b-dgx-spark-vllm), [0xBakeer repo](https://github.com/0xBakeer/Qwen3.8-27B-FP8-on-a-single-DGX-Spark) **[snippet]**.
- Engine comparison, 1xH100, replayed coding-agent traffic: stock vLLM ≈392 tok/s aggregate (504 requests) vs stock SGLang ≈206 tok/s (277 requests); attributed to SGLang running ≤5 concurrent requests on this hybrid-attention model vs 31 for vLLM; single run each — [ZenML benchmark](https://www.zenml.io/benchmarks/sglang-vs-vllm) **[snippet]**. 8xRTX 3090: SGLang+DFlash2 ≈4.3x vLLM single-request speed (confounded by FP16 vs BF16, scheduling) — [CSDN 2026-08-22](https://deepseek.csdn.net/6a8961af662f9a54cb9f6ee3.html) **[snippet]**.
- vLLM backport fork supports Qwen3.8-27B-AWQ on SM80 — [vLLM #40851](https://github.com/vllm-project/vllm/issues/40851) **[read]**.

### Inferences
- Side-by-side with ljqinfer (all self-reported, different workloads): DeepSeek-V4.1-Flash 8xA100 — ljqinfer 191 tok/s headline / 374 measured short-gen vs vLLM 156–203 (community, DSpark n=5) and 320 P90 tok/s/user (PR #66497, synthetic acceptance 3.51, median TPOT 2.82 ms ≈ 355 tok/s). DeepSeek-V4-Flash 8xA100/A800 — ljqinfer 125 vs vLLM forks 83–104 (A800 PCIe, n=4) and 170 (haosdent, hardware unstated). The report should not claim a large single-stream decode advantage over *current* vLLM on V4.1-Flash without a controlled same-node, same-prompt, real-acceptance test.
- Per-step comparison is apples-to-oranges: ljqinfer's "16.14 ms/step" is a speculative verify step yielding (1 + accepted) tokens; vLLM's non-speculative TPOT on 8xA100 is 14.4–14.5 ms on a power-limited box (so vLLM's raw forward step is at least comparable), and vLLM's speculative TPOT is 5.7–6.0 ms greedy.
- Prefill is where ljqinfer's numbers look strongest relative to evidence found: 12,500 tok/s (V4.1) and 8,018 tok/s (V4) on 8xA100 vs vLLM implied ≈3–7k tok/s on 8xA100 (random 128k in 18.9 s; 111k cold in 36.6 s on the power-limited box) — but context lengths differ and ljqinfer's is unspecified.
- GLM-5.3 on 8xA100: no general-engine number exists (not in vLLM recipe hardware list; Flash variant failed to load on the Ampere build as of the issue thread), so ljqinfer's 70 tok/s appears to be the only public figure; the H200 SGLang baseline is 110 tok/s plain / 259–457 tok/s with MTP.
- Qwen3.8-27B: ljqinfer's 160 tok/s on 4xA800 vs 136.9 (plain) / 249.7 (DFlash2) on a single H100 with vLLM; no multi-A100/A800 TP general-engine number was found.

### Gaps
- No vLLM/SGLang number for GLM-5.3 (full) or GLM-5.2 on A100/A800; no Qwen3.8-27B TP number on A100/A800; no official vendor numbers for any of these models on A100.
- No independent, controlled, same-hardware comparison of ljqinfer vs vLLM/SGLang exists anywhere found.
- Hugging Face model-card discussions for the named models were not readable; vLLM recipe pages (which may list per-hardware numbers) were blocked.
- Context length and prompt type behind ljqinfer's prefill/decode figures are not stated per row, limiting comparability.

---

## 3. Known single-stream overheads of general engines

### Takeaway
Measured data points suggest the non-kernel (framework/scheduler/launch) overhead per decode step in a tuned 2026 engine is on the order of a few hundred microseconds to low milliseconds — material when GPU steps are 2–3 ms on H100/H200, but small relative to the 14–16 ms steps on A100. Inter-GPU collective cost and transport choice is a separately tuned item (both engines replace NCCL all-reduce with custom/fused collectives for flagship models).

### Cited Findings
- SGLang kernel-level profile (9-layer proxy of GLM-5.3, H200): median decode step 3.29 ms, of which 2,826 µs is kernels across **278 kernel launches**; ≈460 µs (≈14%) is outside kernels. Kernel costs: `fused_moe` gate/up 77 µs, down 34 µs; o_proj 33 µs; MLA 23.5 µs at 1k context; `fast_topk_v2` 10.0 µs at 3k tokens → 21.4 µs at 32k; **lm_head BF16 427 µs** — [glm-vx issue #29](https://github.com/vx-lang/glm-vx/issues/29) **[read; third-party profile of SGLang]**.
- vLLM v0.6.0 (2024, older): scheduler + input prep + output processing CPU time caused GPU underutilization; fixed partly by multi-step scheduling — [vLLM blog](https://blog.vllm.ai/2024/09/05/perf-update.html) **[snippet]**.
- A community teardown estimates the vLLM Python scheduling loop at 2–4 ms CPU per step vs 1.5–3 ms GPU decode step on H100-class hardware; the same post contains at least one inaccurate claim, so low confidence — [dev.to teardown](https://dev.to/ifnodoraemon/production-llm-inference-engines-teardown-vllm-v1-vs-sglang-vs-tensorrt-llm-vs-llamacpp-57m7) **[snippet, unreliable]**.
- Eager vs graph mode matters enormously: on 2xCMP 170HX (SM80), `--enforce-eager` dropped DeepSeek-V4-Flash throughput from 19.6 to 1.65 tok/s — [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.
- Collectives: vLLM PR #66497 replaces NCCL with "a two-shot Lamport all-reduce, fused with the mHC boundary and the MoE finalize" plus Lamport all-gathers, and on SM90 a "fused all-reduce at the mHC boundary with a deferred MoE reduction" — [PR #66497](https://github.com/vllm-project/vllm/pull/66497) **[read]**. A community A800 build measured custom EP8 AllGather/ReduceScatter at +1.52% throughput and dense BF16 dispatch at +2.94% at C128 over "Marlin dense + NCCL EP8" (2,842 → 2,970 tok/s) — [Tokha233](https://github.com/Tokha233/deepseek-v4.1-flash-a100-turbo) **[read]**.
- Transport sensitivity without NVLink (4xRTX Pro 6000, PCIe, SGLang TP4+EP4): `NCCL_P2P_LEVEL=SYS` (P2P/IPC instead of SHM) cut TTFT 25–30% but changed decode ITL only 2–3% (10.76 → 10.50 ms TPOT at c1) — [SGLang #33422](https://github.com/sgl-project/sglang/issues/33422) **[read]**. Split-K disabled at TP=2 gave ~8% on PCIe Gen2 cards — [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.
- Shared-step interference: in vLLM, "P90 TPOT rises from concurrency 4 onward, because prefill chunks of long prompts share steps with decode" — [PR #66497](https://github.com/vllm-project/vllm/pull/66497) **[read]**. In SGLang at c8 with 90K–238K prompts, mean TPOT balloons to 57–220 ms while median ITL stays 17–18 ms — [SGLang #33422](https://github.com/sgl-project/sglang/issues/33422) **[read]**.
- Long-context decode degradation on general engines: vLLM 8xA100 TPOT 14.4 ms at 16k → ~45 ms at 130k (no spec); random 128k c1 10.8 tok/s — [vLLM #57144](https://github.com/vllm-project/vllm/issues/57144), [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.
- Speculative decoding is the dominant single-stream lever in both camps: 2.3–2.5x greedy, ~1.5–1.7x at temperature 1.0 (vLLM A100); SGLang 36 → 94–134 tok/s; headline vendor numbers use synthetic/simulated acceptance (3.51 vLLM AgentX; 5.5 SGLang) — sources above.

### Inferences
- On A100 with ~14–16 ms steps for a 552B MoE, Python/scheduler overhead (sub-ms to low-ms) cannot explain a large gap; a specialized engine's advantage on A100 must come mainly from kernels (FP8/FP4 emulation paths, sparse-MLA/indexer, GEMV vs GEMM for batch 1), fewer kernel launches via fusion (278 launches per 9 layers in SGLang's proxy), fused collectives over NVLink, lm_head cost (427 µs BF16 on H200 — a visible fixed cost at batch 1), and speculative-decode loop design (draft width, verify fusion).
- A specialized engine can avoid prefill/decode step sharing and long-context scheduling interference that general engines exhibit under mixed load, which matters for per-user latency consistency more than peak tok/s.

### Gaps
- No direct published measurement of NCCL all-reduce latency per layer at batch 1 for TP8 on A100/NVLink, nor a per-step breakdown (scheduler vs kernel vs collective) for vLLM on these models.
- No authoritative 2026 measurement of vLLM's Python per-step overhead (the only number found is from an unreliable teardown).

---

## 4. What general engines support on A100 (SM80)

### Takeaway
A100/A800 are second-class targets: official recipes and vendor benchmarks start at H100/H200; SM80 lacks FP8/FP4 conversion and narrow-precision MMA instructions and the vendor kernel libraries (FlashMLA, DeepGEMM) are SM90+/SM100-only, so support arrived via community forks and, for DeepSeek-V4.1-Flash, an upstream vLLM merge on 2026-11-16 — about two months after the model appeared. DeepSeek-V4-Flash and GLM-5.3 on SM80 remain fork/issue-thread territory.

### Cited Findings
- Hardware limits: "Ampere architecture (A10, A30, A40, A100) AI accelerators do not support FP8 W8A8 quantization due to hardware limitations" — [Red Hat AI supported configurations](https://docs.redhat.com/en/documentation/red_hat_ai/3/html/supported_product_and_hardware_configurations/rhaiis-gpu-quantization-support_supported-configurations) **[snippet]**.
- History (2024–2025, older): vLLM's FP8 Marlin kernel (PR #5975) extended FP8 checkpoints to Ampere as weight-only mixed-precision; but "we don't support MoE FP8 models on Ampere … vLLM uses Triton for its FusedMoE kernel, which doesn't support the FP8 Marlin mixed-precision gemm"; block-wise FP8 + MoE on Marlin came with PR #16850 (v0.9.0), with an A800 user still reporting DeepSeek-R1 FP8 failure — [vLLM PR #5975](https://github.com/vllm-project/vllm/pull/5975), [HF neuralmagic discussion](https://huggingface.co/neuralmagic/DeepSeek-Coder-V2-Instruct-FP8/discussions/1), [HF Qwen3-30B-A3B-FP8 discussion](https://huggingface.co/Qwen/Qwen3-30B-A3B-FP8/discussions/2) **[snippet]**.
- DeepSeek-V4-Flash on SM80 blockers (vLLM #50576, opened 2026-07-31, still open as of 2026-11-13): (1) Triton cannot emit `fp8e4nv` on SM80 — breaks the fused inverse-RoPE FP8 quant kernel and FP8 KV-cache write kernels, and DSv4 *requires* FP8 KV cache (workaround: manual E4M3 bit manipulation); (2) `flash_mla_sparse_fwd` requires SM90a/SM100f; (3) DeepGEMM (`fp8_einsum` for o_proj, MegaMoE) is Hopper+; (4) Marlin repack breaks `wo_a`. Porting also surfaced an int32 overflow in `_fp8_paged_mqa_logits_kernel` (above ≈block 2065) and silently corrupt output at prompt lengths 2049–4096 from an ungated `persistent_topk` kernel — [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.
- First report (2026-04-25): DeepSeek-V4-Flash fails on A800 with DeepGEMM `Unsupported architecture` (hyperconnection code) even with `--enforce-eager`; issue #40851 still open, no maintainer commitment; works only via `wtdcode/vllm-backport` — [vLLM #40851](https://github.com/vllm-project/vllm/issues/40851) **[read]**.
- DeepSeek-V4.1-Flash on SM80 (vLLM #57144, opened 2026-09-16): sparse-MLA backends gated to SM90/SM100; SWA path imports FlashMLA's tile scheduler and every V4.1 layer uses a sliding window; indexer needs DeepGEMM ≥2.8 and SM100 (mxfp4 indexer cache restricted to sm_10x); FP8 KV cache mandatory; "FP8 and FP4 GEMMs fail because sm_80 lacks the required MMA instruction (SM89+)" → route to Marlin or BF16 dequantization; MXFP8 dense linears ([32,32] UE8M0) need emulated dequant; Engram tables (203 GB) don't fit on GPU → pinned host memory via UVA (~189 GiB host RAM per node) — [vLLM #57144](https://github.com/vllm-project/vllm/issues/57144) **[read]**.
- SM80 resource ceilings: DSpark n=5 is the A100 shared-memory ceiling (166,912 B; n=7 needs 204,800 B and fails to compile); adaptive verification unavailable; `--swa-bounded-replay` disabled pending validation; per-rank memory: 36.3 GiB weights, ~7.1 GiB activations/graphs, 30.24 GiB KV (13.6M tokens) — [vLLM #57144](https://github.com/vllm-project/vllm/issues/57144) **[read]**.
- Upstream fix: PR #66497 merged 2026-11-16 states the model "does not run on A100 today" before it, and adds SM80-only CuTe-DSL kernels (incl. an MXFP8 decode GEMV over a packed FP8 copy of dense weights). Accuracy on A100 matches GB300 reference (GSM8K 0.9757 vs 0.9742; RULER NIAH 1.000 at 32K–256K). Caveats: vLLM's only A100 CI step was disabled, A100 tests ran outside CI; A100 AgentX has no points past c16 except c32; A100 accuracy from an earlier revision — [PR #66497](https://github.com/vllm-project/vllm/pull/66497) **[read]**.
- A100-vs-H100 penalty on the same vLLM code/config: median TPOT 2.82 ms vs 1.97 ms at c1 (≈1.43x); P90 tok/s/user 320.0 vs 488.8 at c1, 119.5 vs 215.1 at c16 — [PR #66497](https://github.com/vllm-project/vllm/pull/66497) **[read]**.
- Official recipe coverage excludes A100: vLLM DeepSeek-V4.1-Flash recipe lists H100, H200, B200, GB200, GB300, B300, MI300X–MI355X, Ascend 910B; V4-Flash recipe lists H200 and up (no H100/A100); GLM-5.3 recipe lists B300, H200, MI325X/350X, GB300, Ascend — [V4.1 recipe](https://recipes.vllm.ai/deepseek-ai/DeepSeek-V4.1-Flash), [V4 recipe](https://recipes.vllm.ai/deepseek-ai/DeepSeek-V4-Flash), [GLM-5.3 recipe](https://recipes.vllm.ai/zai-org/GLM-5.3) **[snippet: page titles]**.
- GPUStack publishes a guide for V4.1-Flash-1017 on 8xA100 using a backport image "with Marlin kernels, Triton fallbacks, Engram CPU offload rather than native FP8 paths" — [GPUStack blog](https://gpustack.ai/blog/self-hosting-deepseek-v4-1-flash-1017-on-8-nvidia-a100-gpus/) **[snippet]**.
- SGLang: no A100 path found for DSv4/V4.1; V4.1 support had not shipped in an SGLang release (dev image `lmsysorg/sglang:dev-dsv41`), and even on SM120 it crashed for lack of DeepGEMM schedules/FlashInfer configs — [SGLang #33422](https://github.com/sgl-project/sglang/issues/33422) **[read]**, [petronellatech](https://petronellatech.com/ai/llm-benchmarks/models/deepseek-v4-1-flash/) **[snippet]**.

### Inferences
- The A100 penalty in general engines is less a fixed "FP8 emulation tax" than an availability/maturity gap: for months the model either did not run or ran through BF16-dequant/Triton fallbacks at 40–70 tok/s; once someone wrote SM80-specific kernels (in vLLM's tree), A100 came within ≈1.4x of H100. This is exactly ljqinfer's thesis — per-(model, hardware) kernels — and its window of advantage is the time/coverage gap (GLM-5.3, V4-Flash, A800/910B3, GLM-5.2 on A100), not a permanent structural gap for V4.1-Flash.
- Upstream A100 support is fragile (CI disabled, force-merged, self-reported), which is a maintenance-risk argument for a dedicated engine.

### Gaps
- No isolated measurement of FP8/FP4 emulation cost on SM80 (e.g. Marlin FP4 experts vs BF16 dequant vs MXFP8 GEMV) — the apxml "dequantization overhead" claim is unreliable.
- SGLang, TRT-LLM, llama.cpp status for these models on A100 could not be confirmed; absence of evidence only.
- Could not read the remaining 125k characters of PR #66497's page (review discussion).

---

## 5. Trade-offs general engines make for generality

### Takeaway
General engines optimize for a throughput-vs-interactivity Pareto curve across many models, hardware generations and multi-tenant workloads (prefix caching, 1M context, multimodal, tool calling), and publish headline numbers on Blackwell/Rubin-class hardware; a per-model engine can fix batch width, parallel layout, quantization path and draft strategy for one (model, GPU) pair. But the evidence shows general engines are closing this gap with model-specific code, so the durable differentiators are hardware coverage, configuration burden and batch-1 tuning.

### Cited Findings
- Benchmarks general engines optimize for are throughput-at-SLA: vLLM's headline is throughput at 150 TPS/user on SemiAnalysis AgentX, and 1.7M tok/s/GPU at 387 tok/s/user on Vera Rubin NVL72 — [vLLM on X](https://x.com/vllm_project/status/2107934535749140841), [vLLM on X (Rubin)](https://x.com/vllm_project/status/2121008091538092393) **[snippet]**. Production recipes are constraint-driven ("subject to those two hard constraints, maximize throughput") with disaggregated prefill/decode — [vLLM GLM-5.2 B300 blog](https://vllm.ai/blog/2026-07-23-glm-5.2-nvfp4-b300-pd) **[snippet]**.
- Parallel-layout trade-off is workload-dependent and must be chosen by the operator: DP attention gave +31% prefill on 9x90K concurrent but −20% on a single long request; EP4 ≈ +3%; Marlin ≈5% slower than `flashinfer_mxfp4` — [SGLang #33422](https://github.com/sgl-project/sglang/issues/33422) **[read]**. Ascend guidance: DP2 TP8 for throughput, dp1tp16 with expert-parallel off for low latency — [vLLM-Ascend GLM-5.2 tutorial](https://docs.vllm.ai/projects/ascend/en/v0.23.0/tutorials/models/GLM5.2.html) **[snippet]**.
- Memory-vs-speed trade-offs are exposed as options: Humming (W4A8) experts use 8.3 GiB more per GPU than Marlin (51.86 vs 43.56 GiB), cutting KV capacity from 10.3M to 6.0M tokens; a reviewer objected that the MXFP4-experts-with-BF16-activations path could regress TTFT — [PR #66497](https://github.com/vllm-project/vllm/pull/66497) **[read]**.
- Throughput scaling general engines deliver that ljqinfer's table does not show: on 8xA100, vLLM goes from 2,507 tok/s/GPU at c1 to 22,284 tok/s/GPU at c32 (AgentX accounting incl. cached input); community A800 build reaches 3,040 output tok/s at C128 — [PR #66497](https://github.com/vllm-project/vllm/pull/66497), [Tokha233](https://github.com/Tokha233/deepseek-v4.1-flash-a100-turbo) **[read]**. ljqinfer publishes only B1 and B4 step times — [ljqinfer README](https://github.com/lsdefine/ljqinfer) **[read]**.
- Features carried in the general hot path: prefix caching (65k prompt 19.0 s → 0.45 s; ~96% hit rate on coding workload), 819k–1M context, 16-image multimodal, CPU KV offload (360 GiB), tool-call parsing — [vLLM #57144](https://github.com/vllm-project/vllm/issues/57144), [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**. ljqinfer also lists DRAM prefix caching and model-specific state recovery — [ljqinfer README](https://github.com/lsdefine/ljqinfer) **[read]**.
- Generality costs in correctness/maturity: SGLang long agentic sessions getting `#cached-token: 0` every turn (issue #35129); SGLang stock concurrency of 5 on hybrid-attention Qwen3.8-27B; kernel-selection bugs silently corrupting output on unlisted architectures — [SGLang #35129](https://github.com/sgl-project/sglang/issues/35129) **[snippet]**, [ZenML](https://www.zenml.io/benchmarks/sglang-vs-vllm) **[snippet]**, [vLLM #50576](https://github.com/vllm-project/vllm/issues/50576) **[read]**.
- Specialization has its own costs, visible in a peer project: glm-vx beat SGLang's non-MTP TPOT by ~6% (8.52 vs 9.10 ms) but had 7x worse short-prompt TTFT (626 vs 89 ms) and 45x worse 32k TTFT (114.1 s vs 2.51 s), and SGLang with MTP (2.19 ms) was ~4x faster overall — [glm-vx issue #29](https://github.com/vx-lang/glm-vx/issues/29) **[read]**.

### Inferences
- Where a specialized engine can plausibly beat general engines: (1) hardware/model pairs upstream does not cover or covers late (GLM-5.3/5.2 and DeepSeek-V4-Flash on A100/A800, Ascend 910B3); (2) batch-1 decode step — GEMV-shaped kernels, fused small ops, fixed-width decode graphs, fused NVLink collectives with no NCCL; (3) prefill throughput tuned for one layout; (4) zero configuration search (general engines need a dozen flags and env vars to reach good numbers); (5) predictable latency without prefill/decode step sharing.
- Where general engines retain the edge: high-concurrency throughput and SLA Pareto curves, speculative-decoding maturity (DSpark/MTP/DFlash2 with fused verify), accuracy validation (GSM8K/GPQA/RULER tables), ecosystem features, and — as of 2026-11-16 — competitive or better single-stream decode on 8xA100 for DeepSeek-V4.1-Flash.
- The fair framing for the report: ljqinfer's approach is validated by the fact that vLLM/SGLang had to adopt it (model-specific kernel packages, Lamport all-reduce, CuTe-DSL SM80 kernels); the open question is whether an agent-specialized engine reaches those optimizations sooner/cheaper on unsupported pairs, not whether it is intrinsically faster.

### Gaps
- No same-node head-to-head (ljqinfer vs vLLM PR #66497 build) with identical prompts, real acceptance rates and context lengths; this is the single most important missing datum.
- ljqinfer publishes no concurrency sweep beyond B4, no TTFT, and no accuracy tables in its README, so throughput and quality trade-offs versus general engines cannot be quantified from public material.
