# ljqinfer on Huawei Ascend 910B3 (DeepSeek-V4.1-Flash W4A8 TP8; Qwen3.8-27B W8A8 TP4)

Scope: the two Ascend 910B3 instances in the local clone `/home/user/lsdefine/ljqinfer`:
`ljqinfer-dsv41f-tp8-910b3-w4a8/` (DeepSeek-V4.1-Flash, 8×910B3, TP8, W4A8) and
`ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/` (Qwen3.8-27B, 4×910B3, TP4, W8A8, "DFlash2").
All citations are to files in the clone. The git clone is shallow (1 commit); the stated "536 development commits" survive only as the per-instance `GIT_HISTORY.md` logs, which are the primary development record. "DSV41F" = DeepSeek-V4.1-Flash Ascend instance; "Qwen" = the W8A8 instance below.

---

## Q1. Software stack, language, codebase size, dependencies

### Takeaway
Both Ascend instances are Python orchestration (torch + torch_npu 2.10, CANN 9.0.1, aarch64) over hand-written **AscendC** custom operators plus **CANN `aclnn`** vendor ops called directly through `ctypes`/`libopapi.so`, with **raw HCCL** (via `ctypes`) for tensor-parallel collectives. There is no MindSpore and no vLLM/SGLang runtime; the engines are bespoke. DSV41F is the larger, more hand-kerneled codebase.

### Cited Findings
- DSV41F codebase size: 19,825 lines Python, 7,281 lines C++ (AscendC `.cpp`), 218 lines shell, plus ~51.8k lines JSON (mostly data/benchmarks), 8,166 lines markdown docs; `GIT_HISTORY.md` is 6,879 lines, README 103, AGENT.md 74 (`wc -l` over `ljqinfer-dsv41f-tp8-910b3-w4a8/`).
- Qwen codebase size: 11,666 lines Python, 1,508 lines C++, 905 lines `.h`, 284 shell; `GIT_HISTORY.md` is 863 lines; it has **no** README.md or AGENT.md (only `GIT_HISTORY.md`) — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/`.
- Runtime environment: "Linux/aarch64、8×910B3、CANN、PyTorch/torch_npu", CANN 9.0.1 + torch/torch_npu 2.10 mandatory — `ljqinfer-dsv41f-tp8-910b3-w4a8/README.md` ("运行" and "部署必须使用本机 CANN 9.0.1 + torch/torch_npu 2.10 环境").
- AscendC kernels are compiled with Huawei's `bisheng` (`$A/tools/ccec_compiler/bin/bisheng -x cce --cce-aicore-arch=...`) targeting `dav-c220` (the 910B3 core), with three target variants: `dav-c220` (mixed), `dav-c220-vec` (AIV/vector-only: sampling, norm, attention, hc_finish, kv_prepare, w4_prepare, hc_project), and `dav-c220-cube` (any `*_cube.cpp`) — `ljqinfer-dsv41f-tp8-910b3-w4a8/ops/decode/build.sh`.
- DSV41F decode AscendC kernels built into shared libs: `sampling, norm, attention, gemm, window, hc_project, hc_finish, kv_prepare, w4_prepare, wo_b_cube, draft_vocab_cube, markov_cube, draft_down_cube, source_cube` plus host-side tiling `.bin` files generated with CANN `tiling_api` — `ljqinfer-dsv41f-tp8-910b3-w4a8/ops/decode/build.sh`.
- Direct CANN `aclnn` usage via ctypes against `libopapi.so`: `aclnnDynamicQuant`, `aclnnGroupedMatmulV5`, `aclCreateTensor/aclCreateTensorList`, `aclSetAclOpExecutorRepeatable` for W4A8 MoE — `ljqinfer-dsv41f-tp8-910b3-w4a8/ops/decode/w4a8.py`. Vendor fused `aclnnLightningIndexer` is bound for sparse-attention index scoring (commit "bind vendor fused lightning indexer (aclnnLightningIndexer)", `GIT_HISTORY.md` line ~5266; `ops/decode/vendor_indexer.py`).
- Raw HCCL TP collectives via ctypes against `libhccl.so` (`HcclAllReduce`, `HcclAllGather`, `HcclGroupStart/End`, `HcclGetRootInfo`, `HcclCommInitRootInfo`, `HcclSetConfig` for determinism) — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/model/hccl.py`; DSV41F mirrors this in `strategy/oob.py`.
- Qwen high-level ops use `torch_npu` fused kernels: `npu_rms_norm`, `npu_add_rms_norm`, `npu_dynamic_quant`, `npu_quant_matmul`, `npu_dequant_swiglu_quant`, `npu_swiglu` — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/ops/kernels.py` lines 46–125.
- Qwen custom GDN (gated-delta-net) kernels are a torch C++ extension built with `g++` + pybind, linked against `torch_npu`, using an `NPUBridge` adapter imported from **vllm-ascend / pytorch** (Apache-2.0 `LICENSE.vllm-ascend`, `LICENSE.pytorch`) — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/ops/native/build_gdn_ext.sh`, `ops/native/src/aclnn_torch_adapter/NPUBridge.cpp`.
- Qwen also ships **AOT-compiled, SHA256-pinned** CANN9 GDN kernels (`.npubin` + `.so`: `gdn_kkt`, `solve16`, `merge64`, `recompute`) for the prefill triangular-inverse chain, and a vendor custom OPP package (`gdn_custom_opp`, `custom_opp_compiler_version=9.0.1`) with TBE kernels `ChunkFwdO`, `ChunkGatedDeltaRuleFwdH`, `RecurrentGatedDeltaRule` for `ascend910b` — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/ops/gdn_aot.py`, `vendor/gdn_custom_opp/version.info`, `vendor/SHA256SUMS`.
- Architecture contract (shared layering): "server 管协议, strategy 管调度, model 管执行与状态, ops 管计算" (server=protocol, strategy=scheduling, model=execution/state, ops=compute) — `ljqinfer/PRINCIPLES.md`; enforced as directory layout `server/ strategy/ model/ ops/` in both instances.

### Inferences
- The engines are purpose-built, not forks of vLLM-ascend/MindIE; only vllm-ascend's `NPUBridge` C++ shim (for registering custom aclnn ops into torch_npu) and a vendor GDN OPP are reused. (Based on build scripts and license files.)
- DSV41F leans more on hand-written AscendC (16 decode kernels + a large prefill kernel set); Qwen leans more on `torch_npu` fused ops + vendor GDN kernels, because its heavy compute (gated delta net) has vendor kernels available. (Based on `ops/` contents of each.)

### Gaps
- No build logs or compiler version beyond CANN 9.0.1 are in the clone; actual `.so`/`.npubin` binaries are gitignored (not in archive), so only source + manifests are present.

---

## Q2. W4A8 and W8A8 quantization

### Takeaway
W4A8 (DSV41F) = **4-bit weights / 8-bit (dynamic per-token) activations**, applied to the **routed MoE experts** (FP4→INT4 packed) with the attention/dense backbone kept at FP8/BF16; W8A8 (Qwen) = **8-bit weights / 8-bit dynamic activations** per-output-channel, applied to all linear projections. Both use **dynamic (runtime, per-token) activation quantization** and per-output-channel weight scales; neither log describes an offline calibration dataset. Accuracy is validated by bit-exact/ULP comparison against a slow reference, not by task-accuracy evals.

### Cited Findings (W4A8, DSV41F)
- The released geometry: `"dtype": "fp8"` (backbone), `"expert_dtype": "fp4"` (routed experts) — `ljqinfer-dsv41f-tp8-910b3-w4a8/model/v41_config.json`; contract restates "backbone dtype fp8 / expert dtype fp4" — `ops/contract.md`. On Ascend the model dir is `DeepSeek-V4.1-Flash-1017-w4a8-Ascend` (W4A8 release) — `strategy/decode_worker.py` line ~26 (`MODEL_ROOT`).
- W4A8 decode MoE matmul is CANN `aclnnGroupedMatmulV5` consuming **INT4** weights (logical ND INT4 descriptor, dtype id 29; physically int32-packed `n//8`), a **per-token FP32 `token_scale`** from `aclnnDynamicQuant` (activation→INT8), a **per-expert INT64 scale** and FP32 bias; output FP16/BF16 — `ljqinfer-dsv41f-tp8-910b3-w4a8/ops/decode/w4a8.py` (class `W4A8GroupedMatmul`, specs at lines ~38–60; `DynamicQuant`+`GroupedMatmulV5` plan at lines ~95–120). Supported decode expert geometry asserts `(k,n) in ((5120,576),(288,5120))`, experts `e in (128,384)`, ≤4608 routed rows.
- W4A8 int4 expert path brought up layer-0 end-to-end in commit "prefill layer0: W4A8 int4 expert path end-to-end" (`GIT_HISTORY.md` ~2955); weights loaded into shm wcache in "weights: load the W4A8 release into shm wcache" (~2910).
- "skip redundant aligned W4A8 quantized copy" and "quantize before expert dispatch" — prefill W4A8 activation-quant placement optimizations (`GIT_HISTORY.md` ~5816, ~5824).
- Why W4A8 on 910B3 (inferred/stated): routed MoE weights dominate memory — 40.03 GB device weights per rank after W4A8 packing, fitting in 65.46 GB HBM with room for the 1.5M-token KV pool (`GIT_HISTORY.md` "Load TP8 weights … 8.7s", line ~805).

### Cited Findings (W8A8, Qwen)
- W8A8 linear: `torch_npu.npu_dynamic_quant(x)` (per-token INT8 activation + scale) then `torch_npu.npu_quant_matmul` with a **KxN INT8 weight** and **per-output-channel scale** — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/ops/kernels.py` lines 74–92.
- Weights are per-output-channel scaled (`weight_scale`) with mostly-zero `weight_offset` ("checkpoint stores 440 explicit but identically-zero offsets … normalize an exact zero offset to absent", older torch_npu rejects offset+BF16 output); `native_weight` is materialized once as KxN at load time — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/model/weights.py` lines 1–23, 124–161; model dir `Qwen3.8-27B-W8A8` — `model/config.py`.
- SwiGLU uses fused `npu_dequant_swiglu_quant(... quant_mode=1)` → `npu_quant_matmul` (dequant+activation+requant fused) — `ops/kernels.py` lines 100–119; commit "perf: fuse SwiGLU activation quantization" and "Store W8A8 weights in native NPU layout" — Qwen `GIT_HISTORY.md`.
- The Qwen **DFlash2 drafter runs BF16**, not W8A8 ("The target and the BF16 drafter both use TP4") — `model/dflash2.py` lines 1–7.

### Cited Findings (accuracy validation methodology, both)
- DSV41F established a "TP8 semantic-correctness baseline and reference outputs" and a "verified TP8 generation and compact CED baseline" (`GIT_HISTORY.md` ~4499, ~4582); FP4/FP8 decoders were landed with "bit-exact isolated FP4 scalar decoder", "K32 FP8 activation candidate with bitwise audits", ULP audits against FP64 truth ("910B packed prefill GEMM port with FP64-truth ULP audit", ~42).
- Correctness is parity vs the official reference `/data/models/DeepSeek-V4.1-Flash/inference/model.py` (encoder regime) and 100 bitwise-identical graph replays (CED regime) — `ljqinfer-dsv41f-tp8-910b3-w4a8/ops/contract.md` ("Two shape regimes").
- DSV41F AOT-vs-torch prefill final hidden state is "bounded but non-bitwise: max abs 1.0625, mean abs 0.08004, cosine 0.99802" (W8A16 AOT GDN comparison is Qwen; DSV41F analog) — Qwen `GIT_HISTORY.md` "replace prefill GDN inverse chain with frozen CANN9 AOT kernels".
- Known accuracy caveat: service acceptance "不等同于与旧实现 logits 逐位一致" (not bitwise-identical to the old impl) — `ljqinfer-dsv41f-tp8-910b3-w4a8/README.md`; and an archived known issue of greedy non-determinism (identical greedy request → several distinct outputs) — `reports/b8_engine_probe_20261127.md`, `AGENT.md` ("原基线相同 greedy 请求 16 次出现 5 种输出").

### Inferences
- Both use **dynamic** activation quant (no activation calibration set), so the only offline step is per-channel weight-scale extraction done when producing the quantized checkpoint (the `-W8A8`/`-w4a8-Ascend` release dirs), which is outside this repo. (Based on `npu_dynamic_quant`/`DynamicQuant` usage and the absence of any calibration script.)
- W4A8 is chosen for DSV41F specifically to fit the 384-expert MoE weight mass; W8A8 suffices for Qwen's 27B dense-MoE-hybrid. (Based on weight-size numbers and that only MoE experts are FP4.)

### Gaps
- No calibration dataset, no perplexity/benchmark accuracy numbers for the quantized models are present (validation is numerical-parity only).

---

## Q3. Tensor parallelism across 4/8 NPUs

### Takeaway
TP is **custom SPMD, one OS process per NPU**, using **raw HCCL** (not torch.distributed collectives on the hot path). Qwen is TP4 (devices 4–7); DSV41F is TP8 single-node, and additionally supports **prefill/decode (P/D) disaggregation** across machines via **out-of-band two-rank HCCL domains**.

### Cited Findings
- Qwen SPMD: one process per logical NPU; rank-0 mints `HcclGetRootInfo` (4108-byte root info) to a `/dev/shm` file, peers read it and `HcclCommInitRootInfo`; `all_reduce`/`all_gather`/`barrier` wrap raw HCCL; determinism forced via `HcclSetConfig(0,1)` — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/model/spmd.py`, `model/hccl.py`. Config: `TP=4, WORLD_SIZE=4, DEFAULT_DEVICES=(4,5,6,7)` — `model/config.py`.
- DSV41F TP8: `RANKS_PER_NODE=8`, "one TP8 engine instance per host"; rank must be in `range(8)` — `ljqinfer-dsv41f-tp8-910b3-w4a8/strategy/decode_worker.py` lines ~20, 60.
- TP sharding scheme (both): QKV/gate-up **column-parallel** (`shard_dim=0`), O/down/input-FC **row-parallel** (`shard_dim=1`), hidden states replicated — Qwen `model/weights.py` lines 161, 239–277, `model/dflash2.py` lines 1–7.
- **MoE is TP, not EP, on Ascend**: "weights.py pins the ABI as routed-tp: every rank keeps all 384 experts and owns one intermediate slice, so the combined rows are a partial sum" — DSV41F `GIT_HISTORY.md` "prefill_block: reduce the routed half, the experts are TP not EP" (~1627). (Contrast: the A100 sibling runs routed experts **EP8** — see Q8.)
- Collective optimizations (Qwen): small-message BF16 reduction trees with exact ordering `((rank0+rank1)+rank3)+rank2`, `HcclGroupStart/End` row-batching, all-gather+local-reduce replacing per-row all-reduces — Qwen `GIT_HISTORY.md` "Group row-wise TP all-reduces", "Batch TP reductions with exact BF16 order", "Batch exact TP reductions in DFlash graph" (B4 decode 45.13→32.07 ms).
- DSV41F packs routed+shared MoE TP reductions into one collective and overlaps shared-expert HCCL with routed compute — `GIT_HISTORY.md` "pack routed/shared MoE TP reductions into one collective" (~4870), "Overlap encoder shared-expert HCCL with routed compute" (~3281).
- HCCL determinism explicitly pinned for reproducible reductions — `model/hccl.py ensure_deterministic()`; "pin deterministic HCCL" (DSV41F `GIT_HISTORY.md` ~1763). Captured reductions are nonetheless noted as nondeterministic in one doc ("clarify captured decode reduction nondeterminism", ~5156).

### Cited Findings (P/D disaggregation — DSV41F only)
- Out-of-band handshake: P and D are **not** bound into one torch world; each P-rank/D-rank couple builds a private two-rank HCCL communicator (`HcclGetRootInfo`+`HcclCommInitRootInfo`), with its own stream, transferring by **INT8 byte count** so any dtype passes — `ljqinfer-dsv41f-tp8-910b3-w4a8/strategy/oob.py` (docstring + `ROOT_INFO_BYTES=4108`); `README.md` "当前发布(bbf4569)·PD 分离".
- Rationale: the shared torch world forces lock-step — a KV hand-off closure waits for all 16 ranks to enter the collective, blocked behind the receiver's decode step — `strategy/oob.py` docstring; `reports/pd_transfer_measure.md`.
- Measured P/D transfer: closure size slope **3200 B/token/card** (~3.2 GB/card at 1M ctx; TP8 ~25.6 GB); OOB domain reaches **20.3–20.5 GB/s** per rank after warmup; one handoff (62.8 MB/card) dropped from 0.214–0.241 s to **0.020 s** once off the shared world — `reports/pd_transfer_measure.md` (Step 2/3). The dominant old cost was `transfer.fingerprint()` doing a full device→host md5 verify (now `VERIFY_DIGESTS=False`).
- Async handoff uses two threads: main thread computes, a dedicated sender thread queues KV closures — `README.md`; `strategy/handoff.py` (808 lines), `notes/async_handoff_design.md`.

### Inferences
- The TP design deliberately bypasses torch.distributed to avoid world-wide lock-step and to allow a background receive thread, which is the enabling trick for cross-machine P/D. (Stated directly in `strategy/oob.py` and `pd_transfer_measure.md`.)

### Gaps
- Multi-P/multi-D is "by design" but only **1P1D** is measured; cross-parallelism decode nodes (e.g. EP16) are "未做验证" (unvalidated) — `README.md`.

---

## Q4. Decode: speculative decoding, DSpark / DFlash2, MTP, verify/accept, batching, KV, long context

### Takeaway
Both use **block speculative decoding**. DSV41F uses **DSpark** (a 3-ring MTP-style block drafter, block size 5 → "Q6" verify width 6) fed by target layers 37–39. Qwen uses **DFlash2** (a separate 5-layer BF16 drafter that masks a block of 7 tokens, "block-diffusion" style, with a learned Markov path-selector), verify width 8. Both pre-capture fixed B1/B2/B4(/B8) NPU graphs, commit only accepted prefixes into a paged KV pool, and support very long context (DSV41F 1M engine / 512K API; Qwen 262K) via sparse/linear attention that keeps per-step time roughly flat with context length.

### Cited Findings (DSV41F / DSpark)
- DSpark config: `dspark_block_size=5`, `dspark_target_layer_ids=[37,38,39]`, `dspark_markov_rank=256`, `dspark_noise_token_id=128799`, `dspark_n_routed_experts=128`, `dspark_n_activated_experts=3`, `n_mtp_layers=3` — `ljqinfer-dsv41f-tp8-910b3-w4a8/model/v41_config.json`. README calls it "DSpark Q6" (1 target + 5 draft = 6-wide window).
- The 3 DSpark draft rings are **Past windows 40,41,42** (3 extra "layers" past the 40 model layers); a slot's draft history travels in the Past closure; `export_draft`/`import_draft` move a 7-element receipt for slot migration — `ljqinfer-dsv41f-tp8-910b3-w4a8/model/decode.py` lines ~64, 331–412.
- Per-step mechanics: `seed_prefill` admits the CED tail into draft rings; `NativeDSpark` produces each Q6 window; verify replay is the only production path (no eager fallback); commit is an explicit native transaction after verify, accepted-only → canonical Past rings — `model/decode.py` lines 1–4, 30–32, 266, 290; "publish accepted Q6 pending KV into canonical Past rings" (`GIT_HISTORY.md` ~3852).
- Draft uses a **Markov projection** `[6*B,256]×[16160,256]→FP32` candidate scoring (Cube kernel 36→10 µs) plus a small routed MoE and a vocabulary head — `extra-info/markov_cube_validation.md`; kernels `markov_cube.cpp`, `draft_vocab_cube.cpp`, `draft_down_cube.cpp` — `ops/decode/`.
- Measured acceptance / throughput (DSV41F Ascend): production request logs give **2.77–5.76 accepted tokens/step** (incl. anchor), 165–344 tok/s, **218.9 tok/s with a warm 128K cache** (rev `298a7ad`) — root `README.md`. Overview "Decode 114 tok/s" = mean of **33,403 B1 requests** + 2,130 B4 requests, single-stream TPS mean **113.5446→114** (A2-1/A2-3 logs read 2026-10-27) — root `README.md` step-timing details. 1P1D live: decode median **119 tok/s, MTP accept 3.02 tok/step**, TTFT 0.397/0.485/0.854 s — `ljqinfer-dsv41f-tp8-910b3-w4a8/README.md`.
- Short-generation burst: **373.69–375.03 tok/s**, 4.727 accepted drafts/step (64-token runs); long generation 191 tok/s, 2.065 accepted/step — root `README.md`.

### Cited Findings (Qwen / DFlash2)
- DFlash2 is a **separate model** `Qwen3.8-27B-DFlash2`, 5 layers, BF16, loaded from its own `model.safetensors` — `ljqinfer-qwen38-27B-dflash2-tp4-910b3-w8a8/model/dflash2.py` lines 24–27, 525–560.
- Block-diffusion-style draft: anchor token + **7 MASK tokens** (`MASK_TOKEN_ID=248070`, `BLOCK_SIZE=8`, `NUM_DRAFT=7`) go through the 5 layers in parallel; each draft position yields **TOP_K=16** candidates (`_full_topk`); a learned **candidate selector** (predecessor/successor codebooks + hidden projection) runs a Viterbi-like argmax over the 7 positions to pick one coherent path — `model/dflash2.py` lines 28–30, 445–487 (`_select_path`, `_forward`).
- The drafter is conditioned on the **target's auxiliary hidden states** from `TARGET_LAYERS=(5,19,33,47,61)`, projected by `fc` into the draft context cache; `append_context` writes accepted target features into the draft paged KV pool — `model/dflash2.py` lines 24–27, 517–521.
- Verify width is **fixed at 8** (1 target + 7 drafts); `max_speculative_tokens` was removed as dead config — Qwen `GIT_HISTORY.md` "Remove unused speculative-token config" (`VERIFY_WIDTH=8`); `model/model_api.py` line ~18.
- DFlash2 drafter is **sharded across TP4** (QKV/gate-up column, O/down row, each rank owns local heads + local DFlash KV pages) — `model/dflash2.py` lines 1–7; "Shard DFlash2 drafter across TP4" (`GIT_HISTORY.md`).
- Measured (Qwen Ascend W8A8): B1 **28.276–28.301 ms/step**, B4 **45.024–45.139 ms** (final "immutable base-state kernel" commit, back-to-back vs control −2.2%); **160.15 tok/s**, 4.270 accepted drafts/step (5 long-output logs) — root `README.md`; Qwen `GIT_HISTORY.md` "Speed up B1 GDN recurrent decode with immutable base-state kernel".

### Cited Findings (batching, KV, long context — both)
- DSV41F batching: `DECODE_BATCHES=(1,2,4,8)`, `SLOTS=8`, `MAX_BATCH=8`; startup pre-captures B1/B2/B4/B8 verify+draft graphs; **dynamic boarding** every `BOARD_EVERY=4` rounds with `BOARD_GRACE_S=0.003` s at round boundaries — `strategy/decode_worker.py` lines ~26, 1037, 1209–1215; `AGENT.md`.
- DSV41F KV: physical pool `POOL_TOKENS = 3<<19` = **1.5M tokens**, `MAX_SEQ = 1<<20` = **1M**, `CHUNK=8192`, `REPLAY=128` — `strategy/decode_worker.py` line ~27. KV pool "2M token" per README functional note; engine capacity 1M, API cap 512K — `README.md` ("功能"). "容量混成一个长度" principle: working buffer, physical pool, logical seq limit modelled separately — `PRINCIPLES.md`.
- Qwen KV: `DEFAULT_MAX_CACHED_TOKENS=800_000` (global physical page pool, deliberately independent of per-seq limit), `DEFAULT_MAX_SEQUENCE_TOKENS=262_144`, `KV_PAGE_SIZE=2048`, `max_sequences=8`, `decode_buckets=(1,2,4,8)`, `prefill_chunk_size=12288` — `model/config.py`. B=1..4 unified decode path; B2/B3/B4 pre-captured graphs (`GIT_HISTORY.md` "pre-capture fixed TP4 batch graphs", "add minimal TP4 batched decode path"); KV pool scaled to 800K ("scale TP4 KV pool to 800K tokens").
- Long-context behavior: DSV41F B1 decode is roughly **flat 31.5–33.2 ms** from 90 to 131,076 input tokens (sparse attention) — `reports/decode_context_scaling.md`. Qwen prefill scales 262,144 tokens at **4,780 tok/s** (vs 7,031 @12K) — Qwen `GIT_HISTORY.md` "batch cold GDN checkpoint host clones".

### Inferences
- "DFlash2" is a **draft model** (block-parallel masked-token drafter with a learned path selector), analogous to a block-diffusion / EAGLE-style speculative head but conditioned on multiple target hidden layers; it is not MTP in the DeepSeek sense. "DSpark" is DeepSeek's native MTP-block drafter (3 MTP layers, block 5). (Based on `dflash2.py`/`decode.py` structure and config.)
- "Q6"/"Q8" denote verify window width (6 for DSpark, 8 for DFlash2), matching block_size+1 / BLOCK_SIZE. (Inferred from block sizes.)

### Gaps
- No standalone accuracy comparison of speculative vs non-speculative output quality; acceptance rates are workload-dependent and explicitly "不等于快" (high accept ≠ fast) per `PRINCIPLES.md`.

---

## Q5. Model architecture (what the Ascend engine actually runs)

### Takeaway
DeepSeek-V4.1-Flash is a 40-layer **MLA + DeepSeek-Sparse-Attention** MoE (384 routed FP4 experts, top-6, +1 shared), with **hyper-connections** (4×, Sinkhorn), an **Engram** n-gram memory at layers 1 & 14, a sliding-window+compressed+top-512 sparse attention, and a 32-layer vision tower (multimodal). Qwen3.8-27B is a 64-layer **hybrid** of **Gated-Delta-Net linear attention** (3 of every 4 layers) and full GQA attention (every 4th), dense MLP.

### Cited Findings (DSV41F)
- 40 layers, dim 5120, 64 heads, head_dim 512, rope_head_dim 64, q_lora_rank 1280, o_lora_rank 1024, o_groups 8 (MLA); 384 routed experts / top-6 + 1 shared, moe_inter_dim 2304, score_func `sqrtsoftplus`, route_scale 1.5 — `model/v41_config.json`, `ops/contract.md`.
- Sparse attention ("DeepSeek Sparse Attention" / lightning indexer): `index_n_heads 32, index_head_dim 128, index_topk 512`; `window_size 128`; `compress_ratios` per layer (0 for layers 0,1; 2 for 2–19; 1 for 20–39); `candidate_source_layer 20, candidate_topk_blocks 2048, candidate_block_size 8`; `kv_source_layers [2,8,14,20]`, `index_source_layers [2,8,14,20,24,28,32,36]` — `model/v41_config.json`. SWA (sliding window) + CSA (compressed source attention) + top-512 selected keys per `reports/decode_context_scaling.md`.
- Hyper-connections: `hc_mult 4`, `hc_sinkhorn_iters 20`, `hc_eps 1e-6`, `norm_eps 1e-20` — `model/v41_config.json`; HC collapse/expand/mix fused into AscendC (`ops/decode/hc_project.cpp`, `hc_finish.cpp`); Sinkhorn fused 24.05→9.41 ms (`GIT_HISTORY.md` "fuse 19-iter sinkhorn into AscendC kernel").
- **Engram** = huge learned n-gram embedding memory: `engram_vocab_size 16,000,000`, `engram_num_embeddings [384006168, 384016682]` (~384M rows each), `engram_max_ngram_size 4`, `engram_n_heads 8`, `engram_head_dim 256`, at `engram_layer_ids [1,14]` — `model/v41_config.json`. Stored as **202.76 GB host tables shared read-only** across ranks — `GIT_HISTORY.md` "Load TP8 weights … 8.7s" (~805). CPU n-gram hashing overlapped with compute (`ops/prefill/host_engram.py`, `model/engram_prefetch.py`).
- Multimodal: vision tower 32 layers, dim 1024, 16 heads, patch 14, downsample 3, `image_token_id 129264`, max 1024 image tokens — `model/v41_config.json`; image input end-to-end on NPU (`GIT_HISTORY.md` "feat(server): image input end to end on NPU"); base64 Data URL, image requests skip host prefix cache — `README.md`.
- RoPE/YaRN: `rope_theta 10000`, `compress_rope_theta 160000`, `rope_factor 16`, `original_seq_len 65536`, `beta_fast 32`, `beta_slow 1` — `model/v41_config.json`. 40 layers split: ENCODER_LAYERS=20 run full blocks over the variable chunk; layers 20–39 run only over a fixed 128-row "CED" (compressed-encode-decode) replay pass — `ops/contract.md`.
- Per-rank device weights **40.03 GB** (W4A8), 935 cache units, 1789 tensors; 8×910B3 at **65.46 GB HBM** each — `GIT_HISTORY.md` ~805.

### Cited Findings (Qwen)
- 64 layers, hidden 5120, 24 attn heads, 4 KV heads, head_dim 256, intermediate 17408, vocab 248320, rope_theta 1e7, `partial_rotary_factor 0.25`, max_position 262144 — `model/config.py`.
- Hybrid attention: `full_attention_interval 4` → full GQA attention at layers 3,7,11,… ; the other 48 layers are **Gated Delta Net (GDN) linear attention** (`linear_num_key_heads 16, linear_num_value_heads 48, linear_key/value_head_dim 128, linear_conv_kernel_dim 4`) — `model/config.py` (`full_attention_layers`, `linear_attention_layers`, GDN state shapes); layer_types validated against the checkpoint. MTP: `mtp_num_hidden_layers 1`.
- GDN compute uses causal depthwise conv (kernel 4) + recurrent gated-delta-rule SSM state; decode kernels `gdn_recurrent_b1q8`, `gdn_conv_vec`, `gdn_l2_pair`, `qk_rms_norm_rope_b1q8` (AscendC) and vendor `ChunkFwdO`/`ChunkGatedDeltaRuleFwdH`/`RecurrentGatedDeltaRule` (TBE) — `ops/ascendc/`, `ops/kernels.py` lines 232–376, `vendor/gdn_custom_opp/`.

### Inferences
- The flat long-context decode (Q4) is a direct consequence of DeepSeek Sparse Attention (fixed 512 selected keys + 128 window) and Qwen's linear GDN layers — both make the attention cost per step nearly context-independent. (Based on config + `decode_context_scaling.md`.)

### Gaps
- The exact semantics of "Engram" (learned retrieval memory vs n-gram hash LUT) are only inferable from config/kernels; no design doc defines it beyond the hashing code.

---

## Q6. Memory management

### Takeaway
All device tensors, KV/page pools, graph resources and host staging are **pre-allocated at startup and only reused** (AGENT.md rule 3: no runtime device allocation, no lazy capture). Weights live on **tmpfs** and are staged into HBM with a bounded pinned-ring H2D path; there is a 50 GiB host prefix (cold-KV) cache.

### Cited Findings
- Resource rule: "计算资源预先声明、预分配。启动分配全部设备 tensor、workspace、KV/页表池、图资源及固定 host staging；运行只填充/复用，不扩容、不临时创建设备张量、不 lazy build/capture" — `ljqinfer-dsv41f-tp8-910b3-w4a8/AGENT.md` rule 3; echoed in `ops/contract.md` rule 3.
- Weight residency on tmpfs: canonical layout under `/dev/shm/ljqinfer_dsv41f_tp8` (wcache units + rank manifests + rank blobs + shared host Engram tables); `require_memory()` rejects any disk-backed root — `GIT_HISTORY.md` "Load TP8 weights … 8.7s" (model/shm_layout.py, wcache.py). H2D "staged" mode: bounded pinned ring of two 512 MiB buffers, 16 memmove threads, async copy overlapped → **8.69 s worst-rank** load (vs 30.88 s pageable), ~34 GB/s aggregate, 1 GiB host per rank (vs 37.3 GiB for full pinning).
- Expandable segments allocator used to avoid eager-prefill flushes beside persistent decode graphs: `torch_npu.npu.memory._set_allocator_settings('expandable_segments:True')` — `strategy/decode_worker.py` line ~57.
- Cold (host DRAM) prefix cache: `COLD_CACHE_BYTES = 50<<30` (50 GiB), env `LJQINFER_COLD_BYTES` tunable — `strategy/decode_worker.py` line ~31, `README.md`. Generic cache core is hardware-independent, shared between both repos — `strategy/cold_kv_core.py` (docstring: "新模型、新硬件无需修改本文件"). Qwen analog: `strategy/cold_kv_cache.py`, radix restore (`GIT_HISTORY.md` "add radix cold KV restore for DFlash2").
- Decode owned-storage budget: ~5.08 GB/rank tracked decode tensors at B8 — `reports/b8_engine_probe_20261127.md`. CED graph closed-allocated constant 55,935,988,736 bytes; 1 GiB CANN scratch bound before capture — `GIT_HISTORY.md` "bound CED graph memory".
- GLM-5.3 (A100) shared-KV memory trick cited in root README: cache payload 768→117 KiB/token (84.8% reduction) — root `README.md` (NVIDIA; for contrast).

### Inferences
- Startup is deliberately slow-and-static (35–40 s startup in Qwen logs; ~8.7 s weight load in DSV41F) to guarantee allocation-free, graph-replay hot paths — a core design principle ("动态调度在外，静态计算在内"). (Based on AGENT.md/PRINCIPLES.md and startup timings.)

### Gaps
- Exact HBM high-water breakdown per subsystem at B8 under the current 1.5M pool is "not current" (probe ran under the old 1 Mi pool) — `reports/b8_engine_probe_20261127.md`.

---

## Q7. Serving layer & production evidence (33,403 requests)

### Takeaway
There is a real FastAPI/anyio serving stack with OpenAI `/v1/chat/completions` and Anthropic `/v1/messages` (streaming + non-streaming), image input, reasoning-effort/thinking-budget mapping, and a single-engine worker that does B1–B8 dynamic batching. Production use is evidenced by request-log aggregates (33,403 B1 + 2,130 B4 requests) and multiple dated live-service acceptance runs; the engine also runs as a P/D cluster with a notice-board front end.

### Cited Findings
- API: OpenAI `/v1/chat/completions`, Anthropic `/v1/messages`, streaming+non-streaming, model name `deepseek-v41-flash`, default key `devkey`, API port 8000, engine RPC `127.0.0.1:62001` — `README.md`, `server/service.py` (`MODEL_NAME`), `server/server.py`, `server/openai_protocol.py`.
- Server is async FastAPI (anyio task groups, SSE heartbeats, disconnect watch) offloading to worker threads — `server/server.py` lines ~313–346, 449–472. Two-stage serving script (`scripts/serve.sh`) and P/D script (`scripts/serve_pd.sh`) — `README.md`.
- Sampling/effort: default temperature 1 (sampling) if unset, explicit 0 = greedy, `top_p` supported; reasoning effort low/high/max (official encoding 50/75/100), Anthropic thinking budget → effort mapping (≤2048 low, ≤8192 high); default max_tokens 16384 — `server/service.py` lines 28–60; `AGENT.md`/README temperature semantics; soft thinking budget with quadratic end-bias at 90% of budget (`model/thinking.py`). On-device temperature sampling (`GIT_HISTORY.md` "on-device temperature sampling end to end").
- Scheduler: `strategy/strategy.py` is a synchronous, single-lane orchestrator ("not a threaded scheduler"); `strategy/decode_worker.py` owns the Engine, admission (`admit`, requires idle decode + free slot), B1–B8 `step_rows`, dynamic boarding, EOS/cancel; new prefill >128K waits for the current decode batch — `README.md`, `strategy/decode_worker.py` lines ~377–482, 1037, 1209.
- P/D front end is "A notice board, not a scheduler": `/beat` (decode nodes heartbeat free slots), `/nodes` (online roster + live free slots), registry holds roster, admission backpressure checks slot + KV-page budget (rejection is normal flow control) — `server/server.py` lines ~103–168, `strategy/registry.py`, `strategy/beacon.py`, `README.md`.
- Production evidence (DSV41F Ascend):
  - Overview "114 tok/s" from **33,403 requests that stayed at B1 and 2,130 that stayed at B4**; A2-1 & A2-3 service logs read 2026-10-27; single-stream TPS mean 113.5446 → 114 — root `README.md`.
  - "**DSV41F · 41 production requests**: 165–344; 218.9 with a warm 128K cache; rev `298a7ad`; 2.77–5.76 tokens/step" — root `README.md` service-throughput table.
  - Deployment acceptance runs with cross-machine SHA256-verified sources: `7dfd7d4` (A2-1/A2-2/A2-3, 165 source files identical), `84ecd2c` (66 requests, 8k/36k/128k retrieval, B1/B2/B4 mixed, ~308 s each), `1f05dd3` (cold-cache fix), `bbf4569` (P/D) — `ljqinfer-dsv41f-tp8-910b3-w4a8/README.md`.
  - Live prefill: 131,029 input tokens → prefill 15.064 s / 8,698 tok/s, TTFT 15.987 s; 5-minute observation 59 requests all succeeded — `README.md`.
- Tool-call parsing, DeepSeek message encoding, EOS token set `{248044,248046}` (Qwen) / official V4.1 encoding — `server/encoding_dsv41.py` (933 lines), `server/service.py`; Qwen `model/model_api.py`.

### Inferences
- The 33,403-request figure is an aggregate read from service logs (not a synthetic benchmark), consistent with a genuinely deployed internal service; numbers are explicitly caveated as single observations, not repeatable exclusive benchmarks. (Based on README wording and per-release acceptance notes.)

### Gaps
- Raw request logs, latency histograms, concurrency distributions are not in the archive (gitignored `/data/...` and `artifacts/`); only the aggregated statistics in README/reports remain.

---

## Q8. Differences vs the NVIDIA (A100/A800) implementation of the same model

### Takeaway
Same model, same high-level pipeline (MLA+DSA MoE, DSpark, Engram, cold-KV, vision), but the Ascend port replaced CUDA/Triton kernels with AscendC+aclnn, switched quantization from FP8/FP4 to W4A8, switched MoE from **EP8** to **TP8**, and (at the snapshot captured here) is further along on fused graph-captured decode and P/D disaggregation.

### Cited Findings
- A100 sibling: "routed experts **EP8**; attention/shared-expert projections TP8 on the same eight ranks" — `ljqinfer-dsv41f-tp8-a100-nvlink-sm80/README.md`. Ascend: routed experts are **TP** not EP (Q3). Root README: A100 is "EP8/TP8, FP8/FP4"; Ascend is "TP8, W4A8" — root `README.md` model table.
- A100 uses CUDA/GPU-graph terminology and separate `model/dspark.py`, `model/spec_decode.py`, `model/decode_attention.py`, `model/decode_layer.py`; at its snapshot "GPU graphs and asynchronous offload are not implemented … Packed GEMMs decode bounded weight tiles; this is not an optimized fused kernel runtime" — `ljqinfer-dsv41f-tp8-a100-nvlink-sm80/README.md`. The Ascend instance **has** startup-captured B1–B8 graphs and fused AscendC kernels (Q4/Q1).
- Ascend decode performance is lower than A100 for the same model: DSV41F A100 **191 tok/s** (B1 16.14 ms) vs 910B3 **114 tok/s** (B1 ~35 ms); prefill A100 12,500 tok/s vs 910B3 8,707 tok/s — root `README.md` performance table.
- Reuse pattern: the Ascend port starts from the A100/node09 implementation ("参考仓 S:/ljqinfer_dsv41f_tp8 (node09)"), reusing protocol/scheduling/cold-cache generic code and re-implementing only NPU/kernel layers — `AGENT.md`, `ops/contract.md` (reference column `S` = CUDA impl), `PRINCIPLES.md` rule 1.
- Qwen has both an A800 BF16 (`ljqinfer-qwen38-27B-dflash2-tp4-a800-bf16`) and the 910B3 W8A8 variant; the A800 is BF16/Q8, 910B3 is W8A8/Q8, both TP4 DFlash2 — root `README.md` table. Qwen A800 160 tok/s (B1 23.74 ms) vs 910B3 160 tok/s (B1 28.3 ms).

### Inferences
- The Ascend W4A8 (vs A100 FP8/FP4) and TP-MoE (vs EP) choices reflect NPU constraints: Ascend's efficient low-bit path is INT4/INT8 `GroupedMatmulV5` + dynamic quant, and keeping all experts on every rank (TP) avoids EP all-to-all on the NPU fabric. (Inference from kernel ABIs and the "experts are TP not EP" commit.)
- Ascend trades peak decode speed (~40% lower TPS than A100) for running on available NPU hardware; this matches the project's "put existing/heterogeneous hardware to work" framing. (Based on perf table + README capabilities.)

### Gaps
- Per-instruction A100 kernel details were intentionally not read (out of scope); comparison is at the architecture/quantization/parallelism level only.

---

## Q9. Development process, optimizations with gains, dead ends, methodology

### Takeaway
The logs document an **agent-driven, test-first, commit-per-verified-win** methodology (GA "GenericAgent"): leaf-kernel A/B on-device, correctness-gated before perf-gated, with explicit dead ends recorded. DSV41F was rebuilt operator-by-operator ("plan 1a, op N/16"), then fused; decode was built leaf-by-leaf from a CPU milestone up to B1–B8 graphs.

### Cited Findings (methodology)
- Principles: contract-first; "生产路径唯一" (one production path, no runtime `is_decode`/shape/env branches); candidates validated on an isolated bench then replace the old impl; failures recorded in git messages; "成功推进即提交" (commit each verified advance as a rollback index) — `PRINCIPLES.md`, `AGENT.md`.
- Common-pitfall checklist (measured old code, profiler perturbation, micro-fast/full-slow, implicit sync in `.item()`/`.tolist()`, graph-capture freezing dynamic state, high-accept≠fast, etc.) — `PRINCIPLES.md` "通用踩坑".
- Rebuild discipline: prefill rebuilt as 16 single-implementation operators ("ops/prefill: … (plan 1a, op k/16)"), operator-level tests finding real defects ("record the 1a operator test results and the four defects they found", `GIT_HISTORY.md` ~1462), then assembled with build-time role binding and "zero runtime branch" — DSV41F `GIT_HISTORY.md` lines ~899–1720; decode built from "fixed-resource runtime lifecycle CPU milestone" up (~4369).

### Cited Findings (optimizations with measured gains)
- **Prefill HC Sinkhorn fused** into AscendC: mixes 24.05 → 9.41 ms — `GIT_HISTORY.md` "hc: fuse 19-iter sinkhorn" (~2883).
- **Prefill hyper-connection single-pass / residual expand / collapse**: 2.954→2.827 s, 2.856→2.730 s, 2.707→2.665 s (bitwise-identical) — `GIT_HISTORY.md` ~463/469/475.
- **FP4 MoE unpack vectorized (AscendC)**: −5.85% TP8 latency; MoE FP4 unpack 60.78% paired reduction — `GIT_HISTORY.md` ~371, ~196.
- **Decode selection sort** (scalar heap → A2 hardware Sort/MrgSort): 0.597→0.260 ms/call, 128K step 49.76→46.54 ms, bit-identical; `sel_p2` 4759.6→358.7 µs (−92.5%), median step −1.93 ms — `GIT_HISTORY.md` ~4978, ~4984.
- **Markov projection Cube kernel**: 36→10 µs (−72%), ~0.129 ms B1 estimate — `extra-info/markov_cube_validation.md`.
- **Prefill chunk tuning**: 8192→2048 cut TTFT 1.30→0.67 s — but **reverted** ("small chunks deadlock the device on long prompts"; final chunk restored to 8192) — `GIT_HISTORY.md` ~5478, ~5509, ~5676.
- **Decode leaf fusion** (hc_finish + kv_prepare): model_step 30.915→30.408 ms (−1.64%), wall 31.514→31.038 ms (−1.51%) — `reports/decode_leaf_fusion.md`.
- **Weight H2D staged loader**: worst-rank 30.88→8.69 s (Q6).
- **Qwen**: DFlash2 append graph 67.35→62.29 ms; batched B4 TP reductions 45.13→32.07 ms; batched QK RMSNorm+RoPE B4 leaf 0.879→0.168 ms; AOT GDN prefill 1.684→1.368 s (7,299→8,982 tok/s); B1 recurrent immutable-base-state −2.2% — Qwen `GIT_HISTORY.md` (multiple).

### Cited Findings (dead ends / negative results — explicitly recorded)
- P/D transfer: the original hypothesis (bandwidth/fragmentation/KV-install bound) was **wrong**; the real cost was lock-step wait, then `transfer.fingerprint()` md5 verify (70× the transfer cost) — `reports/pd_transfer_measure.md` (sections "与原假设相反" and "第三步 … 推翻本文前述结论").
- Prefill "drop the bound-plan path from projections": freeing matmul from padded M "buys nothing, which is itself the finding" (1.72/1.50/1.45 s vs 1.644/1.449/1.451 s baseline, within noise) — `GIT_HISTORY.md` ~5621.
- 7 length-bucketed verify graphs collapsed to 1: captured programs were provably identical, buckets were "pure redundancy" (no per-length speedup mechanism) — `GIT_HISTORY.md` ~5195.
- Packed shared-expert Cube path implemented then **reverted** — `GIT_HISTORY.md` ~499/509.
- W4 output-conversion fusion "仍为仓外实验，未合入，尚无可靠整模提速结论" (out-of-tree, no reliable whole-model speedup) — `AGENT.md` current-status.
- B8 token-parity gate "has no discriminating power" (greedy nondeterminism already at B4) — `reports/b8_engine_probe_20261127.md`.
- Decode follow-up experiments (append-RMS, ordered TP4 sum, separate-input gate) → "No reliable B1 gain demonstrated … activate none" — Qwen `GIT_HISTORY.md` "docs: record decode follow-up experiments; no runtime promotion".

### Inferences
- The agent (GenericAgent) treats every change as: isolate leaf → correctness parity → on-device A/B → commit with full measured evidence and rollback metadata; negative results are first-class and committed as docs. (Based on the consistent structure of commit bodies and the reports/ directory.)

### Gaps
- The "536 commits" are only commit *messages*; actual code diffs between versions aren't recoverable from the shallow clone, so gain attribution rests on the (detailed) message bodies.

---

## Q10. Limits and trade-offs

### Cited Findings
- Greedy non-determinism: an identical greedy request can yield several distinct outputs (archived known issue, cause not isolated) — `reports/b8_engine_probe_20261127.md`, `AGENT.md`.
- No bitwise equivalence to the reference: service acceptance explicitly "不等于与旧实现 logits 逐位一致"; CED graph vs eager logits maxdiff 1.2337 (Paris test) — `README.md`, `GIT_HISTORY.md` ~5780.
- Long-context OOM freedom "NOT established" at 1M end-to-end; allocator retries persist (up to 23) — `GIT_HISTORY.md` "bound CED graph memory" (~5792); "per-rank allocation retries" diag (~5848).
- Ascend decode is ~40% slower than A100 for V4.1 (114 vs 191 tok/s) and prefill 8,707 vs 12,500 tok/s — root `README.md`.
- P/D 1P1D parallel throughput is ~0.49× two independent single-node engines, attributed to the slot ratio (8 slots/node in P/D vs 16 single-node), not transfer overhead — `README.md`.
- Static resource model: capacity is fixed at startup; over-length rejected as HTTP 400, >128K uncached admission deferred, API hard-capped at 512K — `README.md`, `server/service.py`, `GIT_HISTORY.md` ~5888.
- Images bypass the host prefix cache (no reuse) — `README.md`.
- Deployment is tightly coupled to CANN 9.0.1 + torch_npu 2.10 and matching rebuilt `.so`/tiling artifacts; "仅回退 Python 不安全" (reverting only Python without matching ABIs is unsafe) — `README.md`, `AGENT.md`.
- Qwen `max_tokens` capped (raised to 16384) — Qwen `GIT_HISTORY.md` "Raise max_tokens cap to 16384".

### Inferences
- The engine optimizes for throughput-under-static-capacity and reproducible graph replay at the cost of flexibility (no runtime fallback, fixed batch buckets, startup-fixed pools) and some numerical drift from the reference. (Based on AGENT.md rules + limits above.)

### Gaps
- No stability/soak-test beyond ~5-minute / ~308-second live observations; "不代表长期稳定性保证" is stated repeatedly.
