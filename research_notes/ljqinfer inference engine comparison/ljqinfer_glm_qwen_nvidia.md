# ljqinfer: GLM-5.2 / GLM-5.3 (8xA100) and Qwen3.8-27B (4xA800) implementations — source-level notes

Source convention: every "Source" is a file in the local clone `/home/user/lsdefine/ljqinfer/`. Abbreviations:
- `G52/` = `ljqinfer-glm52-tp8-a100-nvlink-sm80/`
- `G53/` = `ljqinfer-glm53-tp8-a100-nvlink-sm80/`
- `QW/`  = `ljqinfer-qwen38-27B-dflash2-tp4-a800-bf16/`
- `ROOT/README.md` = repo top-level README.

`GIT_HISTORY.md` in each instance is a flat list of commit messages in development order (no hashes/dates per entry); citations to it quote the commit subject. Nothing was executed; all numbers are the repo's own recorded measurements, not independently verified.

---

## 1. Language/stack, codebase size, build process

### Takeaway
All three are Python-orchestrated PyTorch engines with hand-written GPU kernels, but the kernel technology differs: GLM-5.2 is mostly raw CUDA C++ (`.cu`/`.cpp` PyTorch extensions, ~16K lines), GLM-5.3 is a hybrid of inherited CUDA C++ plus many new Triton kernels, and Qwen/A800 has zero CUDA C++ — it is pure Python with Triton kernels and FlashInfer. Each instance is 13K-29K lines including history/tests; there is no shared library between instances.

### Cited Findings
- Line counts (my `wc -l` over the tree): G52 = 10,244 lines `.py`, 14,169 `.cu`, 2,115 `.cpp` (29,028 total incl. 1,914-line GIT_HISTORY and tests); G53 = 12,047 `.py`, 10,339 `.cu`, 898 `.cpp` (24,880 total; tests excluded from the archive); QW = 12,562 `.py`, no `.cu`/`.cpp` (13,904 total incl. ~45 test files). — Source: directory listing of `G52/`, `G53/`, `QW/`.
- G52 build: `python -m ops.build_selected` compiles each selected operator with `torch.utils.cpp_extension.load` (`TORCH_CUDA_ARCH_LIST=8.0`, `-gencode=arch=compute_80,code=sm_80`), checks the exported ABI symbols, copies the `.so` to `ops/artifacts/<module>-<sha16>.so` and writes `ops/selected_ops.lock.json` with sha256 per role. "Runtime never calls this module." — Source: `G52/ops/build_selected.py:1-94`, `G52/ops/operator_selection.py:1-34`.
- G52 has exactly 13 operator "roles" (iq, down_cache, q8, q8lin, flash, prefill_attn, special_ext, special_quant, route, q6, decode_attn, residual_add_copy, peer_ar); one implementation is pinned per role; "no runtime fallback or implicit compilation is allowed". Locked environment: Python 3.13.9, torch 2.8.0+cu128, CUDA 12.8. CUTLASS is a third-party include for prefill MoE GEMM. — Source: `G52/ops/operator_selection.py:14-30`, `G52/ops/selected_ops.lock.json` (head).
- G52 configuration policy: "all constants hard-coded for this machine/model. No env vars, no CLI params. Change code, not environment." The launch script forbids adding env vars (LD_PRELOAD, PYTORCH_CUDA_ALLOC_CONF, CUDA_VISIBLE_DEVICES...) because a wrong environment "may let /health be OK but the first real request triggers illegal memory access during MONO CUDA Graph capture". — Source: `G52/model/config.py:1-4`, `G52/start_tp8_service.sh` header comments.
- G52 dependencies seen in imports: torch, `gguf` (GGUFReader), numpy, fastapi, NCCL via `torch.cuda.nccl`. Weights are read from a GGUF directory `Huihui-GLM-5.2-abliterated-GGUF/UD-Q3_K_M`. — Source: `G52/model/weights.py:20-25`, `G52/model/wcache.py:35`.
- G53 build: same `python -m ops.build_selected` for the inherited C++ operators plus "other JIT builds follow the source" (Triton); requires "matching Linux / CUDA / PyTorch / Triton environment". Imports: torch (64 files), triton (35 import lines), safetensors, fastapi. — Source: `G53/README.md` ("运行与构建"), import census of `G53/`.
- G53 archive is a curated export: "109 runtime/build source files... tests, benchmark scripts, reports, experiment docs, weights, caches, build products and logs are not included"; `IMPORT_MANIFEST.json` records source host node09, source commit `3322722...`, 86 history messages and a sha256 per file. — Source: `G53/README.md` ("最小归档"), `G53/IMPORT_MANIFEST.json:1-8`.
- QW stack: PyTorch + Triton leaf kernels (`ops/cuda_ops.py`, 519 lines, ~25 `@triton.jit` kernels) + FlashInfer (`flashinfer.single_prefill_with_kv_cache`, `BatchPrefillWithPagedKVCacheWrapper`, backend `"fa2"`, `flashinfer.norm.rmsnorm/fused_add_rmsnorm`) + NCCL via `torch.distributed`. No compile step is described beyond sourcing `scripts/env_tp4.sh` and running `scripts/serve.py`; a systemd unit is provided. — Source: `QW/ops/cuda_ops.py`, `QW/model/cuda_attention.py:1-66`, `QW/model/dflash2.py:18-21,46-55`, `QW/README.md` ("Deployment").
- All three use a 4-layer directory layout `ops/ model/ strategy/ server/`. — Source: `QW/README.md` ("Design"); G52 history "refactor: 4-layer layout (ops/model/strategy/server) + tests".

### Inferences
- The stack shifted over time from hand-written CUDA (G52, earliest) toward Triton (G53, QW). The QW CUDA port reached its performance with no native C++ at all; the heavy GEMMs are plain `F.linear` (cuBLAS) and attention is FlashInfer FA2.

### Gaps
- No requirements file / pinned versions for G53 or QW (only G52's lock file records torch/CUDA versions). FlashInfer/Triton versions are not stated.

---

## 2. Decode loop and terminology (Q6/Q8, MTP, DFlash/DFlash2, "full decode round")

### Takeaway
"Qn" is the verify width: the number of token positions the target model evaluates in one speculative step (1 already-authorized token + n-1 drafts). GLM-5.2 uses the model's native MTP head (block 78) run recurrently to produce 5 drafts (Q6); GLM-5.3 and Qwen use DFlash2, a separate small drafter model that fills 7 mask positions in one parallel forward pass conditioned on target hidden features (Q8). A "full decode round/step" = draft + target verify + token selection + commit, and yields 1..Q tokens; ms/step is therefore not ms/token.

### Cited Findings

**Q notation**
- G52: `Q_MAX = 6  # fixed verify width: base + 5 MTP drafts`. — Source: `G52/model/config.py:54`.
- G53: `VERIFY_Q = 8`; README: "DFlash2, Q8 verify (anchor + 7 drafts)". — Source: `G53/model/glm53_mtp_pool.py:9`, `G53/README.md`.
- QW: `BLOCK_SIZE = 8; NUM_DRAFT = BLOCK_SIZE - 1`; history: "fixed VERIFY_WIDTH=8 (one target plus seven drafts)". — Source: `QW/model/dflash2.py:27-28`; `QW/GIT_HISTORY.md` "Remove unused speculative-token config".
- "B1Q6", "B4Q8" etc. = batch size x verify width; a CUDA graph is captured per (B,Q) shape. — Source: `G52/model/batch_decode.py:466` (`engine.base_graphs.get((B, Q_MAX))`); `QW/model/model_api.py:282-306`.
- Caution: in G52, "Q6"/"Q8" ALSO appear as GGUF quant-type names (Q6_K embedding/LM head -> `q6_lookup.cu`; Q8_0 attention -> `q8_cublas.cu`, "Q8 MMVQ" kernels). The README's "12K context, Q6 full decode round" refers to verify width 6. — Source: `G52/model/weights.py:10-16,99-109`; `ROOT/README.md` ("Step timing and aggregation").

**GLM-5.2: native MTP, recurrent draft chain**
- The MTP module is GGUF block 78 ("blk.78 nextn draft"): `enorm`, `hnorm`, `shared_head_norm`, `eh_proj (D, 2D)` and one full transformer block (attention + "special" MoE). Input = `eh_proj(concat(rmsnorm(token_embedding)*enorm, rmsnorm(base_hidden)*hnorm))`. — Source: `G52/model/weights.py:139-146`; `G52/model/decode_backend.py:888-900`; history "MTP: blk.78 nextn draft (mtp_forward T>=1, mtp_kv, prompt-shift prefill); accept@1=0.75".
- Drafts are produced by running the single MTP head recurrently (`_recurse_drafts`: feed its own token and hidden back `count` times). The MTP block has its own KV cache (`mtp_caches`) over a shifted token stream. — Source: `G52/model/batch_decode.py:292-301,304-350`.
- Step (`mtp_step`): build candidates `[base, d1..d5]` -> `decode_candidates` replays the BxQ6 base graph, provisionally appending Q KV rows and returning logits `[B,Q,V]` + hidden -> `_sample` picks a target token per row and accepts drafts while `row[offset] == draft` -> rewinds the MTP cache to committed length and runs `mtp_draft_chain_batched` (a fused chain CUDA graph that rebuilds the accepted prefix and drafts the next 5) -> `commit_candidates` shortens the logical KV length by `Q - accepted`. On exception all host-side lengths are restored ("Provisional KV bytes past these lengths are unreachable and will be overwritten"). — Source: `G52/model/batch_decode.py:179-248,363-434`.
- Timing scope of the headline 43.17 ms: "Canonical synchronized decode benchmark (prefix=12288, Q=6, 25 rounds, first 5 discarded): B1 p50 43.170 ms, B2 p50 65.984 ms, B4 p50 110.115 ms. Timing covers Base Q6 verify, sampling, MTP draft chain, commit, and all-TP GPU synchronization; one-time MTP prime is excluded." — Source: `G52/GIT_HISTORY.md` "checkpoint: full MTP decode below 45 ms".
- Acceptance (G52): Q4 control 176/246 drafts accepted (71.54%) vs first Q6 bring-up 181/400 (45.25%); live traffic "mtp_acc/step mostly 1.7-2.3"; README long-output logs: mean 1.063 accepted drafts/step, measured 41.84 tok/s (estimate 47.80). — Source: `G52/GIT_HISTORY.md` "decode: bring up fixed-width B1Q6 verify", "metrics: surface MTP decode_steps/accepted_tokens end-to-end"; `ROOT/README.md` ("Output throughput and draft acceptance").

**GLM-5.3 and Qwen: DFlash2 drafter (separate model, one-shot block drafting)**
- G53 DFlash2 is an external checkpoint (`/mnt/data2/kw/GLM-5.3-DFlash2`), "Adapted from the GPU140 Qwen DFlash2 execution contract (not native GLM MTP)". Validated config: hidden 6144, intermediate 12288, 6 layers, 64 heads / 8 KV heads, head_dim 128, sliding_window 2048, `block_size 8`, `conv_group_size 16`, `conv_kernel_size 2`, `selector_top_k 16`. — Source: `G53/model/glm53_dflash.py:1-3,13,36-46`.
- Drafter input = embeddings of `[anchor, MASK x7]` (target embedding table reused); each layer: RMSNorm -> data-dependent grouped "convolution" over the 8 positions (`attention_conv`/`mlp_conv` base kernel + projected coefficients) -> attention over (context KV window + the 8 block positions, `is_causal=False`) -> grouped conv -> SwiGLU MLP -> grouped conv. — Source: `G53/model/glm53_dflash.py:145-160,116-130`.
- Drafter context is NOT its own token history: it is K/V projected from target-model hidden states. Features are taken "post-layer, pre-final-norm" at `TARGET_LAYERS = (5, 19, 33, 47, 61, 75)` (GLM) / `(5, 19, 33, 47, 61)` (Qwen), concatenated, passed through `fc`, RMSNorm, then per-drafter-layer K/V projection + RoPE, appended to an independent paged pool (`MTPKVPool`, page 64, 1 KV head per rank). "Only accepted target context is appended; draft mask/anchor rows never persist." — Source: `G53/model/glm53_engine.py:1-6`, `G53/model/glm53_mtp_pool.py:1-10`, `G53/model/glm53_dflash.py:87-101`; `QW/model/dflash2.py:1-8,26`.
- Output head: per mask position, top-16 candidates from the target LM head (each rank top-16 of its vocab shard -> all-gather -> global top-16), then a candidate selector scores transitions `unary + einsum(pred_codebook[prev], succ_codebook[cur], hidden_proj)` and a greedy chain walk (`dflash_path_select`) picks one token per position starting from the anchor. — Source: `G53/model/glm53_dflash.py:132-143,161-165`; `QW/model/dflash2.py:909-936,958-966`.
- Round structure (G53 `Generator.generate`): `proposals = draft.draft(anchor)` -> `block = [anchor]+proposals` -> `engine.verify(block)` (Q8 target graph, writes scratch-suffix KV) -> selector picks target tokens for all 8 positions -> `accepted_prefix` -> `extension = block[1:accepted] + [predicted[accepted-1]]` (accepted drafts + one bonus target token) -> `engine.commit(consume, on_commit=draft.append)` publishes only the consumed prefix and appends committed features to the drafter KV -> next anchor = last emitted token. — Source: `G53/model/glm53_generate.py:12-16,128-160`.
- G53 phase profile: "verify 42.72..42.75, draft 3.71, commit 0.71..0.72 ms" of a 48.62 ms round; later isolated draft 3.595 -> 3.214 ms. — Source: `G53/GIT_HISTORY.md` "Optimize complete Q8 decode round to 48.62ms on A100 TP8", "Integrate bitwise DFlash fusion".
- G53 commit-side graphs: one CUDA graph per accepted length n=1..8 for projecting committed features into drafter KV ("exact matrix shape for each accepted length"; eager 2.76-3.07 ms -> graph 0.56-0.64 ms). — Source: `G53/model/glm53_dflash.py:198-244`; `G53/GIT_HISTORY.md` "Optimize complete Q8 decode round to 48.62ms".
- QW drafter is also TP4-sharded: "Hidden states stay replicated, while QKV/gate-up are column-parallel, O/down/input-FC are row-parallel, and each rank owns only its local attention heads and DFlash KV pages" (32 heads / 8 KV heads, head_dim 128, window 2048, top-k 16). — Source: `QW/model/dflash2.py:1-8,29-43`.
- QW phase split (CUDA): B1 full round 26.594 ms with "CUDA-event verify ~23.40 ms dominates". On the NPU predecessor: decode 31.551 ms/step = draft 5.378 + verify 23.926. — Source: `QW/GIT_HISTORY.md` "test(cuda): measure 12K prefill and fixed B1-B4 Q8 rounds", "feat: add dynamic sequence boarding to TP4 decode".
- QW README: "Decode step includes draft, verification and commit, NOT latency per output token." — Source: `QW/README.md` ("Design").
- "MTP" in the Qwen tree is a leftover plugin ABI: `model/mtp.py` defines a replaceable `MTPBackend`; `EngineConfig.mtp_backend = "qwen_native"`; history calls it "an unreferenced remnant of the original one-layer qwen_native MTP scaffold". Production path is DFlash2. — Source: `QW/model/mtp.py:1-8`, `QW/model/config.py` (`EngineConfig`), `QW/GIT_HISTORY.md` "Remove unused speculative-token config".

**Acceptance numbers (README table)**
- Mean accepted drafts/step: GLM52 1.063 (41.84 tok/s measured); Qwen A800 3.345 (159.81 tok/s measured, 183.05 estimated); GLM53 12-case full model 69.76 tok/s; GLM53 "32K counting test" 7.000 accepted/step = 171.79/173.01 tok/s (best case: 8 tokens per 46.617 ms round). Estimated TPS formula = 1000/step_ms x (1 + accepted drafts/step). — Source: `ROOT/README.md` ("Output throughput and draft acceptance").
- G53 sampling hurts acceptance: "Accepted drafts/step 1.715 vs 1.460 (-14.9%), worst seed -31.45%" (greedy vs T=1,p=.95 on long prompts). — Source: `G53/GIT_HISTORY.md` "Implement request-owned exact top-p selection on stable greedy core".

**Verification / sampling correctness**
- All three use "sample (or argmax) from the target at every verify position, then accept the longest draft prefix that equals the target's own choices". Emitted tokens are always target-selected tokens; the drafter only decides how many positions are reused. — Source: `G52/model/batch_decode.py:363-381`; `G53/model/glm53_generate.py:1,12-16` ("only target predictions authorize output"); `QW/SAMPLING.md` ("Drafting remains unchanged; sampled target tokens are accepted by longest matching draft prefix").
- G52: default is temperature-1 full-softmax `torch.multinomial` over base logits for the initial token and every verify row; argmax only behind `LJQ_MTP_GREEDY=1`. No top-p/top-k in this code path. — Source: `G52/model/batch_decode.py:353-360`; history "decode: sample MTP verify at temperature one".
- G53: exact nucleus sampler in Triton — stable full-vocab sort, FP64 block masses, inverse-CDF with a caller-supplied FP64 uniform ("request seed/output-position RNG"), graph-capturable, "no host decisions or hidden RNG"; rank0 samples and broadcasts to peers. Validated against "400 independent oracle cases, distribution test". README: default `temperature=0.5, top_p=0.95`, `temperature=0` greedy; sampling path additionally blocks re-emitting an assistant role header ("a structural constraint, not the unconstrained raw sampling distribution"). — Source: `G53/model/glm53_sampling.py:1-84`; `G53/GIT_HISTORY.md` "Implement request-owned exact top-p...", "Default service temperature to 1 and wire per-request target sampling"; `G53/README.md`.
- QW: positive temperature = top-k 20 then top-p 0.95 via Gumbel/exponential-race: each rank sends local top-20 triples `(logit, global id, Exp(1) noise)` in one all-gather; host merges to global top-20, truncates at nucleus, picks `argmax(scaled_logit - log(noise))`. "The global top-k is a subset of the union of local top-k sets"; the random exponential travels with the candidate "so all ranks make the same decision without a second collective or synchronized generator state". Greedy path gathers only each shard's (max value, index) instead of vocabulary logits. Verified with "12000 draws per temperature distribution and tail-exclusion checks". — Source: `QW/model/sampling.py:1-94`, `QW/model/model_api.py:308-331`, `QW/SAMPLING.md` (top).
- QW controlled T0 vs T1 whole-step cost: 24.053 vs 24.113 ms (+0.25%) in one test; 24.06 vs 24.38 ms (+1.31%) after the top-k change; T1 needed more steps (370-402 vs 306 for 1024 tokens). — Source: `QW/SAMPLING.md` ("Controlled whole-decode step comparison", "Live truncation acceptance").

### Inferences
- DFlash2 behaves like a one-step masked block predictor (anchor + 7 `[MASK]` -> 7 tokens in a single non-autoregressive forward pass with a learned pairwise re-ranker). The code contains no iterative denoising loop, so "diffusion" is not an accurate description of the runtime; "block/mask-fill drafter conditioned on target hidden features" is. Where the DFlash2 checkpoints come from (training) is not in the repo.
- Sample-then-match verification is distribution-preserving by construction (each emitted token is drawn from the target conditional given the already-emitted prefix), but it accepts fewer drafts than rejection-sampling-style speculative decoding would; the recorded acceptance drop under sampling (G53 -14.9%; QW 306 -> 370-402 steps) is consistent with that.
- Because DFlash drafts 7 tokens for ~3-5 ms while GLM-5.2's recurrent MTP chain costs 5.6-8.5 ms for 5 lower-quality drafts, the drafter change is the main lever behind GLM-5.3's higher tokens/step (see section 6).

### Gaps
- No per-position acceptance histogram for any instance in the shipped files; only aggregate accepted-drafts/step.
- Number of layers of the Qwen DFlash2 drafter is read from its `config.json` at runtime and is not hard-coded in the lines I read (5 target feature layers are hard-coded).
- G53 history shows sampling work being reverted and redone ("Restore complete pre-sampling tree cce6604 for greedy MTP validation"); whether repetition penalty (default 1.1, added earlier) survives in the final tree was not verified. README default (T=0.5) differs from the history's "default temperature 1" commit; README is presumably the final state.

---

## 3. Tensor parallelism, collectives, and "rank-max"/"slowest-rank" timings

### Takeaway
There are two different TP runtimes. GLM-5.2 is a single process driving 8 GPUs with 8 persistent threads/streams, NCCL plus custom in-kernel peer-to-peer collectives over NVLink that are captured inside CUDA graphs. GLM-5.3 and Qwen use one process per GPU (SPMD) with `torch.distributed` NCCL collectives and a Unix-socket/RPC control plane; "rank-max"/"slowest-rank" timing means the per-step wall time is taken from the slowest rank process.

### Cited Findings
- Sharding scheme (G52, same idea in the others): hidden state replicated on all ranks; attention heads sharded (64 heads -> 8/rank), FFN/expert intermediate channels sharded (12288 -> 1536/rank; routed expert 2048 -> 256/rank), output projections (`o`, `down`) column-sharded so each rank produces a partial that is sum-all-reduced; low-rank `q_a`/`kv_a` replicated; embedding and LM head sharded by vocabulary. "one of two [all-reduces] per block". — Source: `G52/model/weights.py:77-131`, `G52/model/config.py:10-30`, `G52/model/runtime.py:74-78`.
- G52 runtime: `TPRuntime` owns 8 `torch.cuda.Stream`s and 8 persistent device-bound worker threads synchronized by two `threading.Barrier(TP+1)`; `run(fn)` fans a per-rank closure out and joins; NCCL communicators are created in-process with `torch.cuda.nccl.init_rank`. — Source: `G52/model/runtime.py:14-78,156-185`.
- G52 per-layer decode body: attn project -> peer gather -> attention -> `all_reduce(partial)` -> FFN -> `all_reduce(partial)` -> residual add; LM head = per-rank matvec + `nccl.reduce` to rank 0. — Source: `G52/model/decode_backend.py:421-471`.
- G52 custom collective `peer_ar_os.cu`: "one-shot symmetric peer allreduce for tiny fp16 messages (TP8 NVLink)". Each rank's kernel writes its payload directly into a mailbox slot on every peer device (peer-mapped memory), does `__threadfence_system`, publishes a sequence flag with `atomicExch_system`, spin-waits (`__nanosleep(64)`) until all peers' flags reach the sequence, then sums in fixed order with FP32 accumulation. Sequence numbers come from an in-kernel counter so it is "replay-monotonic" and CUDA-graph capturable. Same file also has peer meta-broadcast, latent gather, BF16 gather, FP16 root broadcast and distributed argmax. — Source: `G52/ops/peer_ar_os.cu:1-84,866-883`.
- Gains recorded for it: "MONO decode: in-graph one-shot peer allreduce (78-layer single graph/rank, -3~4ms/step)"; later "peer_ar_os: 8-block ar_oneshot (per-lane flags), leaf AR 0.055->0.021ms exact; e2e 12k 98.68->94.55ms". — Source: `G52/GIT_HISTORY.md`.
- "MONO" = one CUDA graph per rank containing all 78 layers including the collectives; replay = embed graphs -> NCCL all_gather -> pack graphs -> mono graphs -> final norm -> LM matvec graphs -> NCCL reduce. — Source: `G52/model/decode_backend.py:828-862`.
- Ordering pitfall recorded: "A spin-wait P2P collective must be submitted on every rank before any rank queues its dependent Nova suffix. Keeping all three phases in one per-rank callback deadlocks warm-up at rank0." And an earlier race: graph replays on default streams while NCCL ran on side streams -> "all_reduce raced graph writes", fixing it cost Q1 32.1 -> 27.3 tps. — Source: `G52/model/decode_backend.py:443-448`; `G52/GIT_HISTORY.md` "fix(decode): route phase-graph replays onto capture streams".
- "TP synchronization" in the G52 headline means the benchmark includes "all-TP GPU synchronization" (all 8 GPUs synchronized before the clock stops). — Source: `G52/GIT_HISTORY.md` "checkpoint: full MTP decode below 45 ms".
- G53 runtime: "rank-per-process TP8 engine"; launched as `python -m torch.distributed.run --standalone --nproc-per-node=8 -m server.engine_server`; engine asserts `dist.get_world_size()==8`; collectives are `dist.all_reduce`, `dist.reduce_scatter_tensor`, `dist.all_gather_into_tensor`. "Call all ranks identically." — Source: `G53/model/glm53_engine.py:1-3,35-37`, `G53/start_tp8_service.sh`, `G53/ops/sparse_index_tp.py:20-27`.
- G53 TP-specific tricks: "shard replicated MLA projections across TP8" style ownership; "pair TP query ownership to reuse sparse MLA KV across 16 heads"; "shard index queries to eliminate full-score TP reduction"; embedding = masked local lookup + all-reduce, logits = all-gather. — Source: `G53/GIT_HISTORY.md` (sparse commits); `G53/model/weights.py:1-6`.
- QW runtime: `SPMDRuntime` = "One-process-per-visible-CUDA-device"; `dist.init_process_group("nccl", init_method="file://...")`; supervisor `scripts/serve_engine.py` spawns 4 rank processes (rank 0 runs the engine HTTP server, ranks 1-3 run `follower_main`), with an AF_UNIX control plane (`strategy/control_plane.py`: `Rank0Coordinator`, `FollowerControlServer`). A800 box is PCIe, not NVLink ("Dedicated A800 PCIe"). — Source: `QW/model/spmd.py:1-73`, `QW/scripts/serve_engine.py:13-60`, `QW/README.md` (first paragraph).
- QW reduction precision: verify graph all-reduces in FP32 ("Return FP32 reduction; the following residual norm performs BF16 rounding") to make results batch/commit invariant. — Source: `QW/model/decode_graph.py:228-232`; history "fix(cuda): make TP4 Q8 batch and commit invariant".
- Timing definitions: G53 "A100 TP8 complete-round B1/B2/B3/B4 rank-max means: 43.73/62.27/78.30/96.00ms; samples 30/30/32/34 after first 6 rounds"; "2 warmups + 5 alternating rank-max wall samples". QW: `"aggregation": "slowest rank median"` with `decode_ms {1: 23.74, 2: 29.72, 3: 36.36, 4: 40.43}`, and "three measured samples per case using max-rank elapsed"; NPU ancestor: "each round measured by the slowest rank". — Source: `G53/GIT_HISTORY.md` "Batch GLM53 attention projections and DFlash compute", "Project V before paired prefill exchange"; `QW/GIT_HISTORY.md` "perf(cuda): column-major Down layout", "perf(cuda): eliminate GDN checkpoint copy".

### Inferences
- "Rank-max mean" (G53) = for each round take max over the 8 rank processes' measured wall time, then average over rounds; "slowest-rank median" (QW) = take, per rank, the median step time and report the slowest rank (or equivalently max-rank per sample then median — the exact order is not spelled out). Both are conservative since ranks must rendezvous at collectives anyway.
- The G52 in-kernel spin-wait all-reduce depends on NVLink peer memory access and a single process owning all devices; this is why it was not carried to the SPMD engines, which use stock NCCL (G53 graphs still capture NCCL collectives via torch.distributed; not verified in detail).

### Gaps
- Did not read how G53 captures `dist.all_reduce` inside CUDA graphs (stream handling) line by line; history only says "Fix CUDA capture stream aliasing... high-priority root separated from normal MoE side streams".
- No NVLink vs PCIe ablation exists in these files.

---

## 4. Precision/quantization and fitting the models in memory

### Takeaway
GLM-5.2 runs directly on a mixed-quantization GGUF (UD-Q3_K_M) with kernels that dequantize on the fly; GLM-5.3 starts from an FP8 checkpoint and converts only the routed MoE experts to group-64 INT4 (attention decoded to FP16); Qwen/A800 is plain BF16 (27B fits in 4x80 GB). KV caches are paged pools shared by all requests, with host-DRAM "cold" prefix caches.

### Cited Findings
- G52 weights: "Every weight is loaded as raw quantized bytes (the kernels in the .so dequant on the fly) except norms / router / eh_proj"; attention matrices Q8_0, embedding/LM head Q6_K, routed experts in IQ/K quants — special layers {8,75,76,77,78} use per-layer types from the map `1=IQ3_XXS, 2=IQ4_NL, 3=Q3_K, 4=Q4_K, 5=Q5_K, 6=Q6_K` (e.g. layer 8 = IQ4_NL gate/up + Q5_K down). Model geometry: D=6144, 78 layers (+MTP block 78), vocab 154,880, 64 MLA heads, q rank 2048, kv latent 512 + rope 64 = 576-wide cache row, 256 routed experts top-8 (8 groups, 4 kept) + shared expert, layers 0-2 dense. — Source: `G52/model/weights.py:1-17,28-38`, `G52/model/config.py:8-46`.
- G52 KV: FP16, `[page, 2048 tokens, 576]` per layer per rank, replicated on all 8 ranks; `EXECUTION_LEN = 210*1024` -> 105 pages / 215,040 tokens shared by all requests through per-request page tables. — Source: `G52/model/runtime.py:89-114`, `G52/model/config.py:48-50`; history "increase KV pool to 210K tokens".
- G52 extra residency traded for speed: routed-expert "Down cache" for the frozen top-24 experts per layer ("568 cache/map pairs (71 layers x 8 ranks), 4.992 GiB/rank", later "Q8-DP4A routed Down cache remains active at 2.808 GiB/rank"); LM head materialized as resident FP16 for cuBLAS GEMM; free memory gate ">=3 GiB" per GPU. — Source: `G52/GIT_HISTORY.md` "perf(moe): cache selected routed Down experts for B1Q6", "checkpoint: full MTP decode below 45 ms", "decode: batch LM head with resident FP16 GEMM"; `G52/model/routed_down_cache.py:1-12`.
- G52 fast startup: `wcache` snapshots final device-layout bytes into `/dev/shm/ljqw/tp8.blob` so each fresh process only does H2D ("register ~10 GiB/s, H2D 8-GPU aggregate ~70 GiB/s"); initial GGUF load is "~5 min". — Source: `G52/model/wcache.py:1-22`.
- G53 weights: source `GLM-5.3-UNCENSORED-FP8` (safetensors; FP8 weight + `weight_scale_inv` per 128x128 block); "Decode source FP8 attention to FP16 without Q8 requantization"; dense layers 0-2 gate/up/down -> BF16; routed experts -> `layer{L}_g64_rank{r}.safetensors` with `gu`+`gu_scale` and `down_int4`+`down_int4_scale` (signed nibbles, FP16 scales, group 64). README: "not a whole-model INT4; the original model cannot be deleted". — Source: `G53/model/weights.py:18-20,71-96`, `G53/model/glm53_layer_weights.py:1-3,38-46`, `G53/README.md`.
- G53 INT4 quantizer is data-free: "RTN candidate, clipping search and four least-squares refinements... Synthetic output mean relL2 reduced 10-13 percent versus matched RTN". Kernel variants exist for "INT4 gate/up with INT4 or FP8 down". — Source: `G53/GIT_HISTORY.md` "Add data-free groupwise INT4 MSE scale optimization", "Retire legacy GLM52 MoE and implement four GLM53 routed kernels".
- G53 KV: FP16 `(78 layers, capacity/64 pages, 64, 576)` plus a per-indexer-layer sparse-attention index pool `(…, 64, 128)` FP16, plus the BF16 drafter KV pool; service capacity `MAX_TOTAL_TOKENS = 144*1024`, `MAX_BATCH = 4`. Startup check exercised B1-B4 at full leased context: "peak allocated 73.58746 GiB". Prefill chunk reduced 12K -> 8192 after a reproduced OOM. — Source: `G53/model/glm53_engine.py:44-49`, `G53/strategy/glm53_strategy.py:16-23`, `G53/strategy/glm53_capacity.py`; history "Bound GLM53 prefill chunks and gate readiness on full-capacity execution".
- G53 cold (host) prefix cache: public KV stored once for all 8 ranks and restored by pipelined NCCL broadcast — "Unique payload 768 to 117 KiB/token... cold load 0.684-0.691s to 0.123-0.129s" (64K); budget raised to "five contexts (82.3 GiB total)", `COLD_CACHE_BYTES` 88,370,380,800. — Source: `G53/GIT_HISTORY.md` "Store public cold KV once across TP ranks; restore via pipelined NCCL broadcast", "Raise GLM53 host prefix cache...", "Unify total COLD_CACHE_BYTES...".
- QW: "Target BF16 TP4"; `w8a8_linear` keeps its historical name "but INT8 payloads raise instead of being dequantized in the hot path"; `allow_bf16_reduced_precision_reduction = False`. Model geometry (labelled "Qwen3.5-27B (directory name Qwen3.8)"): hidden 5120, 64 layers, vocab 248,320, 24 Q heads / 4 KV heads, head_dim 256, MLP 17,408; every 4th layer is full attention (16 layers), the other 48 are linear-attention "GDN" (gated delta rule recurrent state, conv kernel 4). — Source: `QW/README.md`, `QW/docs/cuda_ops_abi.md`, `QW/model/spmd.py:20`, `QW/model/config.py:1-60`.
- QW memory: global KV pool `DEFAULT_MAX_CACHED_TOKENS = 800_000` tokens shared across sequences, per-sequence limit 262,144, page 2048, GDN state checkpoints every 1024 tokens for cold restore; host cold pool target 80 GiB. — Source: `QW/model/config.py:13-20`, `QW/strategy/cold_kv_cache.py:1-14`.

### Inferences
- GLM-5.2 fits because the GGUF is ~3-bit average for the expert bulk and is never expanded (except the selected 24-expert Down caches and the LM head); GLM-5.3 fits by 4-bit experts plus FP16 attention, at ~73.6 GiB peak per 80 GB card with a 144K-token pool — i.e. context capacity (144K vs GLM-5.2's 215K pool) was traded against a larger-precision model representation. This is my reading of the numbers, not a statement in the repo.
- Qwen's KV pool can be huge (800K tokens) because only 16 of 64 layers keep per-token KV (1 KV head per rank); GDN layers keep fixed-size recurrent state.

### Gaps
- Total on-GPU weight bytes per rank are not recorded for G52 or QW.
- No end-task quality evaluation of GLM-5.3 INT4 vs FP8 is recorded; history explicitly says "no broad quality certification" and reports only top-1 agreement 96.9-100% / KL .0008-.0186 in a B4 shadow test.
- GLM-5.2 quality impact of Q3_K_M GGUF is not discussed.

---

## 5. Kernel-level optimizations and recorded gains

### Takeaway
The histories read as long A/B ledgers: each commit states leaf and end-to-end numbers, an exactness check (often bitwise), and scope limits. The biggest GLM-5.2 decode wins were int8 `dp4a` MoE kernels and a Tensor-Core split-K FlashMLA rewrite (~100 ms -> 43 ms per Q6 round at 12K); GLM-5.3's were sparse-MLA live-tile skipping plus CUDA-graphing the commit path (70 -> 43.6 ms) and joint batching (B4 146 -> 96 ms); Qwen/A800's were a chain of small fusions (26.6 -> 23.74 ms), ending with the "down_layout" change.

### Cited Findings

**GLM-5.2 decode (B1, 12K context, ms per Q6 verify/round)**
- CUDA graphs: "Q1 CUDA-graph path hits 32tps"; MTP draft as graph replay "e2e 13.1->21.4 tps (accept .81), draft ~45ms->graph replay". — Source: `G52/GIT_HISTORY.md` (early entries).
- "perf(attn): shard replicated MLA projections across TP8": base graph 50.370 -> 47.814 ms (-5.07%). — ibid.
- "perf(decode): overlap shared and routed MoE branches" (dual-stream graph): 63.62 -> 61.16 ms (-3.9%). — ibid.
- "perf(mtp): fuse replay communication and reuse quantized Down": draft chain 8.33 -> 7.12 ms; then "overlap special MoE and parallelize exact Q3 gate-up": 6.85 -> 5.63 ms. — ibid.
- "feat(moe): promote dual-row down_cache decode (~0.91x SHORT step)". — ibid.
- "flash_mla TC BQ48 rewrite: mma.sp-free HMMA shared-K kernel... e2e verify 30k 131.7->85.8ms, 4k 97->88.8ms". — ibid.
- "moe gu: dp4a int8 kernel... 12k verify p50 88.8->77.4ms". — ibid.
- "decode attn: TC48 v2 batched split-K flash MLA": chunk split over device-side `kend_max` instead of pool capacity; "e2e 12k MTP verify: B1 74.6->54.8ms, B2 136.5->93.3ms". — ibid.
- Bug found: MoE launcher grid mismatch "left rows 128-255 of routed hidden unwritten" in all 75 MoE layers; fixing it cost 54.8 -> 58.2 ms (the faster number was half the work). — ibid. "fix(moe): gu launcher grid.y mismatch".
- "moe down_cache v8: dp4a int8 down proj + gu smem staging (chain -20%, e2e B1 58.2->53.4ms, B2 100.6->90.6ms)"; v9 LUT dequant -> 52.9 ms. — ibid.
- Then batching of grouped Q8, LM-head rows, KV postprocess, cuBLAS GEMM for output projection and FP16 LM head, "optimize routed Down cache with exact Q8 DP4A" -> checkpoint 43.170 ms (B2 65.98, B4 110.12). — ibid.
- Prefill attention kernel (`paged_prefill_mla.cu`) ledger at 32K append: 111.23 -> 72.70 ms (even-division KV load, 1.53x) -> 65.92 (cp.async) -> 62.97 (split K tile, overlap DMA) -> 57.19 (softmax scores in registers) -> 49.04 (split-K NSPLIT=2: "1024 blocks / 108 SMs = 9.48 -> 10 waves (94.8% eff); 2048 blocks = 18.96 -> 19 waves (99.8%)") -> 47.61 (one head per block, 16 warps). Each step "bit-identical" or <=9.5e-7 vs previous. — ibid.
- Routing decision by E2E, not microbench: fresh 32K prefill "tc 1988 vs paged 1817 tps (+9.4%)" but append 32K+8K "tc 720 vs paged 926 tps (-22%)", so the TC path is gated on K0==0. — ibid. "prefill: route tc_mla fast path only on fresh prefill".
- Cold KV: pinned-memory backend, "optimize cold KV restore over NVLink", layer-contiguous blocks. — ibid.

**GLM-5.3**
- Routed INT4/FP8 MoE kernels (Triton): decode T6/8/128 1.394/1.786/26.435 -> 0.546/0.723/11.185 ms; prefill 8K/16K 254/507 -> 41.7/77.8 ms; then 12K prefill 59.71 -> 11.77 ms via "per-call dequant and pipelined BF16 GEMM" reusing a 1.5 GiB BF16 scratch ("never cache expanded layer weights"; "about 25.3% of 312 TF/s"). — Source: `G53/GIT_HISTORY.md` "Optimize routed INT4/FP8 MoE tiles...", "Optimize 12K routed prefill...".
- Sparse attention: ported from the DeepSeek-V4.1 instance ("sparse: port DSV41f exact TP8 index selection", "dsv41f-derived paged MLA"), exact top-k with radix selection; "Remove context buckets with live-length scoring and frozen batch graphs" (verify graph count stays 4 across contexts). — ibid.
- Full-model prefill: 12,288 tokens, 78 layers: 3.19 s -> ... -> 2.398 s -> 2.201 s = 5,583 tok/s ("Register softmax/max reduction, PAGE64 specialization and exact fused RMS"); "Full-model 2-second target remains unmet." — ibid. "Integrate SM80 prefill optimizations; full-model 2.39826 -> 2.20094 s".
- Decode round: "Remove slow Q8 MoE kernel and restore existing decode implementation... Q8 verify median 59.034ms versus prior ~288ms"; 70.14 -> 48.62 ms (-30.7%; skip empty MLA tiles, shared RMS/RoPE, graph-captured DFlash append); 48.62 -> 43.79 ms (fused small-row RMS, lop3 INT4 unpack, wider down tile, MLA live-tile prescan); 44.10 -> 43.62 ms (bitwise DFlash fusion). "40ms target NOT met." — ibid.
- Batching: fixed cohorts B2/B3/B4 = 76.08/111.89/146.09 ms -> joint batching ("Joint B*8 attention/index projections, TP gathers/reduction, router/shared/head GEMMs and DFlash") = 62.27/78.30/96.00 ms; B4 probe: attention 1.218 -> 0.565 ms, draft 12.94 -> 3.67 ms, verify 125.07 -> 85.22 ms. — ibid. "Batch GLM53 attention projections and DFlash compute".
- Long context: "Reuse split MLA for Q8 decode: 32K API host step 83.3 to 45.8ms". — ibid.

**Qwen3.8-27B / A800 (CUDA port)**
- Triton leaves vs reference (us, CUDA-graph median): GDN recurrent B1 10.69 vs 252.17; conv B4 2.42 vs 38.37; dflash grouped conv 1.64 vs 15.66; qk_norm_rope 1.94 vs 79.71; chunk prefill T512 93.0 vs 527.0. — Source: `QW/GIT_HISTORY.md` "ops: CUDA/Triton leaf kernels behind the frozen KernelBackend ABI".
- Fixed-M32 GEMM: every verify projection (incl. LM head) pads rows to exactly 32 so B1-B4 use identical GEMM geometry -> batch-invariant bits ("batch 32/32 and split 38/38 bitwise equal"). — Source: `QW/model/decode_graph.py:197-217`; history "fix(cuda): make TP4 Q8 batch and commit invariant".
- Projection packing: q/k/v (full attention), qkv+z (GDN) and gate+up (MLP) are concatenated into single weights so one GEMM per group is launched. — Source: `QW/model/decode_graph.py:219-226,251-262,285-294`; `QW/model/weights.py:201-222`.
- B1 full-round ledger (ms): 26.594 baseline -> 26.275 (fused M32 verify packing) -> ~26.21 (argmax exchange gathers shard winners, B4 44.12 -> 43.43) -> 25.895 -> 25.659 (fused activation padding) -> 25.497 (post-reduce norm fusion) -> 25.07 (fused logical KV gather) -> 24.95 (shared packed attention mask) -> 24.645 (fused GDN conv-SiLU-QK norm) -> 24.217 (fused GDN gate prep) -> 24.107 (draft QK RMS-RoPE) -> 23.975 (attention gate packing) -> 23.867 (draft path selection) -> 23.74 ("column-major Down layout"). — Source: `QW/GIT_HISTORY.md` (sequence of `perf(cuda)`/`decode:` entries).
- "down_layout" precisely: the MLP down-projection weight is re-materialized once at load time as `w.t().contiguous().t()` — same logical (output-major) tensor, but memory is column-major (non-contiguous view), so `F.linear` takes a different GEMM path; "native B1 24.00 -> 23.74ms", six state fields bit-exact on all four ranks. Final numbers from that commit: decode B1/B2/B3/B4 = 23.744/29.718/36.363/40.434 ms, prefill 5,699.8 tok/s, "slowest rank median". — Source: `QW/model/weights.py:207-209`; `QW/GIT_HISTORY.md` "perf(cuda): column-major Down layout; native B1 24.00 -> 23.74ms".
- Prefill: 12K = 5,635 tok/s; "eliminate GDN checkpoint copy; 12K prefill 5648 -> 5694 TPS"; README headline 5,696. Attention is FlashInfer FA2 over the paged pool "without gathering KV". — Source: `QW/GIT_HISTORY.md`; `QW/model/cuda_attention.py:26-56`.
- Stated unmet targets: "Targets <20 ms / 10k TPS remain unmet... no hardware impossibility claim"; rejected: "Split-K QKV+Down rejected for logits RRMSE 1.14-1.21%". — Source: `QW/GIT_HISTORY.md`.

### Inferences
- In all three engines the verify pass dominates (G53: ~42.7 of 48.6 ms; QW: ~23.4 of 26.6 ms), so draft cost is nearly free and the remaining lever is acceptance rate or verify cost.
- The QW "down_layout" gain (~1%) is a memory-layout effect inside cuBLAS/ATen for a transposed-stride weight; the repo does not explain the mechanism, only measures it.

### Gaps
- No profile breakdown by operator for the final G52 43 ms round in the shipped files (the "12k Amdahl reports" referenced in history are not in the archive).
- G52 prefill throughput is blank in the README; history has only older numbers (~2,000 tok/s fresh 32K, ~925 tok/s append).

---

## 6. GLM-5.3 vs GLM-5.2 (70 vs 42 tok/s); what is shared across instances

### Takeaway
Per-step cost is essentially the same (43.7 vs 43.2 ms at B1); GLM-5.3 gets ~1.67x tokens/s because each step commits more tokens (Q8 DFlash2 drafter vs Q6 native MTP with ~1.06 accepted drafts). Instances are standalone forks: GLM-5.3 was literally initialized from a GLM-5.2 snapshot, then had its MoE, attention, weights and TP runtime replaced, importing ideas/code from the Qwen (DFlash2) and DeepSeek-V4.1 (sparse MLA, cache lifecycle) instances by copy rather than through a common core.

### Cited Findings
- "Initialize GLM-5.3 workspace from GLM-5.2 TP8 snapshot. Source snapshot: 1cff864...; Runtime code unchanged; GLM-5.3 not yet adapted." — Source: `G53/GIT_HISTORY.md` (first entry).
- "Retire legacy GLM52 MoE and implement four GLM53 routed kernels... Remove 16 legacy MoE/cache sources and stale bindings; preserve non-MoE recipes. Old engine entry explicitly blocked until FP8 loader and integration are ready." — ibid.
- Inherited files still present byte-for-size in G53: `model/batch_decode.py` (655 lines), `model/decode_backend.py` (1,460 vs 1,461), `ops/peer_ar_os.cu` (884), `ops/nova_flash_mla.cu` (1,391), `ops/nova_decode_q8_mmvq_tn.cu` (1,443), `server/glm52_tokenizer.json`, etc. New G53-specific files are prefixed `glm53_*` and `sparse_*`, `moe_*`, `dflash_*`. — Source: line-count listing of `G52/` and `G53/`.
- G53 header: "No legacy native MTP path"; weights: "No GGUF, CP delta or native MTP". — Source: `G53/model/glm53_engine.py:1-2`, `G53/model/weights.py:1`.
- Cross-instance borrowing recorded: DFlash "Adapted from the GPU140 Qwen DFlash2 execution contract"; KV pool "adapted from GPU140 Qwen's paged pool"; sparse attention "port DSV41f exact TP8 index selection"; "Reference: dsv41f_eptp8 3659e84 normalization fusion"; "Align GLM53 prefill cache lifecycle and service controls with v41f"; "Add DSV41F-style request-owned soft thinking budget"; "Share hardware-independent cold KV core with A2"; QW sampler "adapted from ljqinfer_dsv41f_tp8"; QW cold cache "Like the GLM52 backend"; QW logging "reuse node09 request metrics and decode summary". — Source: `G53/model/glm53_dflash.py:1-3`, `G53/model/glm53_mtp_pool.py:1`, `G53/GIT_HISTORY.md`; `QW/SAMPLING.md`, `QW/strategy/cold_kv_cache.py:1-5`, `QW/GIT_HISTORY.md`.
- Numbers: G52 B1 43.170 ms, B4 110.115 ms, 1.063 accepted drafts/step, 41.84 tok/s. G53 B1 43.73 ms (rank-max mean; 43.616 in the 12-case suite), B4 96.00 ms, 69.76 tok/s (12-case mean). — Source: `ROOT/README.md` tables; respective GIT_HISTORY entries.
- The QW/A800 instance is itself a port of the Ascend W8A8 instance: its history begins with NPU work (AscendC, HCCL, CANN 9.0.1) and switches at "Add independent HF BF16 correctness reference for CUDA TP4" / "ops: CUDA/Triton leaf kernels behind the frozen KernelBackend ABI"; later "chore: remove experiments and retired NPU artifacts from CUDA release". README: "This is the CUDA port, not the historical NPU W8A8 deployment." — Source: `QW/GIT_HISTORY.md`, `QW/README.md`.

### Inferences
- Implied tokens/step: G53 69.76 tok/s x 0.0436 s ≈ 3.04 tokens/step (≈2.0 accepted drafts + anchor/bonus) vs G52 41.84 x 0.0432 ≈ 1.8-2.06 tokens/step. So the 42 -> 70 difference is almost entirely drafter quality/width, not kernel speed. (My arithmetic from README numbers.)
- GLM-5.3 is also a different model architecture at the attention level (it has per-layer "indexer" weights and sparse top-k MLA), so the two engines are not an apples-to-apples engine comparison; equal step time despite Q8 vs Q6 and FP16 attention suggests the 5.3 verify path is more efficient per row.
- "Reuse" in ljqinfer = fork + agent-guided transplant with the donor's commit referenced in the message; the shared artifact is the development history and conventions (4-layer layout, ABI freezing, A/B gates), not a library. The one explicit exception is the "hardware-independent cold KV core" shared between G53 and the Ascend host (`strategy/cold_kv_core.py`).

### Gaps
- No controlled experiment isolates drafter vs kernels between 5.2 and 5.3; workloads for the two TPS numbers differ (5 long-output logs vs 12-case suite).

---

## 7. Serving layer, features, limits and trade-offs

### Takeaway
Each instance ships a two-process service: an engine server (internal RPC on :62001 with `/generate`, `/stop`, `/cancel`, `/health`) and a FastAPI facade exposing OpenAI `/v1/chat/completions`, Anthropic `/v1/messages`, `/v1/models`, with SSE streaming, tool calls, thinking controls, prefix (cold-KV) caching, cancellation, and dynamic batching up to B4 with mid-decode "boarding". Limits are explicit: batch <= 4, fixed verify width, hard-coded paths/hosts, and many "not certified" caveats.

### Cited Findings
- Routes: all three facades have `GET /health`, `GET /v1/models`, `POST /v1/chat/completions`, `POST /v1/messages` (G53 adds `/v1/messages/count_tokens`); engine servers have `/generate`, `/stop/{id}`, `/cancel/{id}`, `/health`. Auth via dependency (`authorize` / `require_api_key`; QW key from `/etc/ljqinfer-tp4.env`). — Source: `G52/server/server.py:101-275`, `G53/server/server.py:102-280`, `QW/server/server.py:92-390`, `*/server/engine_server.py`; `QW/README.md`.
- Split of engine and API: G52 "Split inference engine from API service"; G53 launcher waits for engine readiness (up to 900 x 2 s) before starting HTTP. — Source: `G52/GIT_HISTORY.md`; `G53/start_tp8_service.sh`.
- Batching/scheduling (G52): "strategy: batch concurrent requests with cancellation"; resident Base B1/B2/B4 and MTP Q1-Q6 graphs; "support safe mid-decode boarding" with active-row compaction, epoch KV leases with append-only pages, `boarding_interval_steps=128`. — Source: `G52/GIT_HISTORY.md`; `G52/model/batch_decode.py:455-461`.
- G53: resident B1-B4 graphs reused across epochs, "commit-point boarding", page maps compacted without KV copies; per-request decode tok/s under concurrency C1/C2/C4/C8: 137.68->109.40 / 36.58->87.05 / 19.75->54.11 / 18.19->47.40 and E2E aggregate C4 65.87 -> 157.45 tok/s (historical baseline, not interleaved; "Singleton decode regression remains"). README service table (later revision): 58.19/50.56/27.47/27.28 per request, aggregate 54.02/93.88/102.95/103.33 tok/s. — Source: `G53/GIT_HISTORY.md` "Implement resident GLM53 batching with commit-point boarding"; `ROOT/README.md` ("Service throughput").
- QW: decode B1-B4 with dynamic boarding at safe decode boundaries, FIFO admission, cancellation at safe points; verify graphs are bucketed by (batch, context capacity) with capacity doubling from a minimum, some pre-captured ("Preallocate common TP4 verify graph capacities"). — Source: `QW/model/model_api.py:246-306`; `QW/GIT_HISTORY.md`.
- Prefix caching: G52 "chained cold KV cache reuse", "partial radix cold KV caching" in pinned host memory (target 80 GiB, 2K-token blocks hashed); G53 128K prompt "first/repeat TTFT 48.665/2.722 s"; QW radix cold restore incl. GDN recurrent-state checkpoints and drafter KV. — Source: `G52/strategy/cold_kv_cache.py:14-16`, `G52/GIT_HISTORY.md`; `G53/GIT_HISTORY.md` "Bound GLM53 prefill chunks..."; `QW/strategy/cold_kv_cache.py:1-5`.
- Features: thinking on/off and effort (G52 "wire chat template thinking controls"; G53 low/high/max effort, `output_config`, adaptive thinking, soft thinking budget defaulting to 80% of a 16,384 max-output cap, `finish_reason: length` / `stop_reason: max_tokens`), tool calls, HTTP-disconnect cancellation for non-streaming, QW `max_tokens` default 8192 capped at 16,384, stream heartbeat test. — Source: `G53/README.md`; `G53/GIT_HISTORY.md` (last ~10 entries); `QW/GIT_HISTORY.md` "Raise max_tokens cap to 16384"; `QW/tests/test_stream_heartbeat.py` (listing).
- Limits stated by the repo itself:
  - G52: validated shapes only; batched outputs can diverge from serial after near-tie logits ("Q8 FP16 tile-order noise is amplified autoregressively"); MTP prime for long prompts is eager, not graphed. — `G52/GIT_HISTORY.md` "perf(attn): shard replicated MLA projections", `G52/model/batch_decode.py:342-344`.
  - G53: "B>1 long greedy sequences differ" from B1; unresolved cold/hot cache output discrepancy ("cold!=hot in both... not fixed or root-caused"); "Strict semantic baseline 14/18 vs candidate 12/18"; "Maximum-context and many-bucket stress and independent HF quality parity remain unverified"; rare repetition loops ("No claim to fix rare The loops"). — `G53/GIT_HISTORY.md`.
  - QW: "Configured context capacity is not a blanket numerical or performance acceptance claim"; known 1-element BF16 norm mismatch (abs 0.00195) kept as a failing test; a live T1 article had a wrong word ("Do not claim the wrong-word problem is fully resolved"); under live mixed load some requests ran 14.9-60 tok/s ("no claim of stable >100 tok/s"). — `QW/README.md`, `QW/SAMPLING.md`.
- Deployment specificity: absolute paths, host IPs (10.176.40.140, node09), physical GPU indices and Python interpreters are hard-coded. — `QW/README.md`, `QW/scripts/serve_engine.py:5`, `G52/start_tp8_service.sh`, `G53/README.md`.
- Model provenance: G52 and QW run "Huihui ... abliterated" checkpoints; G53 runs "GLM-5.3-UNCENSORED-FP8". — `G52/model/wcache.py:35`, `QW/model/config.py:11`, `G53/model/weights.py:19`.

### Inferences
- These are single-tenant, latency-oriented deployments: max 4 concurrent decode rows, no continuous batching beyond that, and per-request TPS drops substantially with concurrency (G53 C4 ≈ 27 tok/s/request in the README table). Aggregate throughput tops out near 100-160 tok/s, far below what a throughput-oriented server would target on 8 GPUs.
- "Directly deployable" requires reproducing the authors' exact machine layout or editing constants; the engines are specialized artifacts rather than portable software.

### Gaps
- No load test beyond 8 clients; no multi-day soak results in the shipped files ("Live restart and long production soak pending").
- Did not read `server/service.py` / `openai_protocol.py` line by line (tool-call parsing details, logprobs, n>1, JSON mode support unknown).

---

## 8. What GIT_HISTORY.md shows about the agent-driven process

### Takeaway
The histories show a disciplined measure-gate-commit loop executed at high cadence: every change carries leaf and end-to-end timings, an exactness criterion, explicit scope disclaimers, and frequent reverts/rejections recorded as first-class commits. They also show characteristic agent failure modes (silent half-work bugs, benchmarks that measured nothing, over-eager dead-code deletion) being caught by gates rather than by review.

### Cited Findings
- Scale: G52 history is ~290 commit messages (1,914 lines); G53 manifest says 86 messages; QW ~130 entries. — Source: `G52/GIT_HISTORY.md`, `G53/IMPORT_MANIFEST.json:5`, `QW/GIT_HISTORY.md`.
- Commit message as lab notebook: typical entries list Validation / Boundary / Evidence path / unmet targets, e.g. "40ms target NOT met... No universal latency claim"; "Targets <20 ms / 10k TPS remain unmet; no hardware impossibility claim"; "No new GPU benchmark run per user request". — Source: `G53/GIT_HISTORY.md` "Optimize SM80 decode kernels: 48.62 -> 43.79 ms"; `QW/GIT_HISTORY.md`.
- E2E beats microbenchmarks as the decision rule: "Micro-benchmarks favored flat everywhere but E2E reversed for t/grouped; gating decided strictly on E2E profile"; flash W16/S4 had leaf wins 0.72-0.88x but "both fast... 12k=144.1ms (1.37x), 30k=261.3ms (1.91x)" -> rolled back; autopsy: "Old bench_leaf used k0=0 so kend=1 regardless of nk; 8k+ wins were overhead A/B not long-KV". — Source: `G52/GIT_HISTORY.md` "ops/mmvq: batch rms flat-launch...", "fix(decode): rollback flash Q6 W16/S4", "docs(ops): strict flash leaf autopsy".
- Recorded dead ends: fused metadata-broadcast leaf (-1.8%/-7.9%) reverted; native T6 Q8 attention 12.47% slower; static hot Gate-Up cache 5.1% slower; LM-head multi-T 0.39x-0.84x; residual-RMSNorm fusion rejected because output diverged at token 23 despite 1.63x leaf gain; "PPM_OPT_FINDINGS.md" with "11 falsified axes"; "archive 54 dead ppm variants"; G53 "full Triton reduction changed real-model routes and was rejected"; QW "Split-K QKV+Down rejected for logits RRMSE 1.14-1.21%". — Source: respective GIT_HISTORY files.
- Revert storms: a block of five perf commits is reverted one by one, a fix lands ("fix(ops): preserve global prefill provider visibility"), then all five are re-applied via "Revert "Revert ..."" — i.e. bisect-by-revert. — Source: `G52/GIT_HISTORY.md` (around "perf(decode): fuse residual add with FFN norm").
- Hard bugs found and root-caused: (a) `RTLD_GLOBAL` symbol interposition between prefill and decode `.so` causing a "cold-start bistable kv_a-zero bug (7/12 cold runs bad)", followed by a machine-enforced symbol-isolation contract test; (b) MTP chain graph captured in the default allocator pool so later eager allocations overwrote graph-baked addresses ("drifting verify-corruption heisenbug"); (c) NCCL-vs-graph stream race producing NaN; (d) "initial automated removal wrongly deleted the paged_kv_scatter_cuda call inside production... (prefill KV never written -> garbage output)"; (e) MoE launcher computing only half the rows for a period, making earlier speed numbers too good. — Source: `G52/GIT_HISTORY.md`.
- Process tooling built along the way: operator pinning + lock file with sha256, "isolated decode operator laboratory" (`operator_lab` candidates with REPORTs), "transactional kernel hot swap" dev daemon, `wcache` so "every experiment now runs in a fresh process", ABI-freeze tests, black-box server acceptance suite ("6/6 PASS") re-run after refactors, a "GOLDEN TP8" recovery-point commit. — Source: `G52/GIT_HISTORY.md`; `G52/model/wcache.py:1-8`; `G52/ops/build_selected.py`.
- Long mechanical refactor runs: ~60 consecutive `refactor(model)/(decode)` commits each removing one unused thing, including one immediately reverted ("Revert "refactor(model): remove unused special layer constant""). — Source: `G52/GIT_HISTORY.md`.
- Honesty conventions in measurement: alternating/ABBA order, cold-process A/B, "old1/new/old2" sandwiches, drift normalization, declaring non-interleaved comparisons as "Historical ... not interleaved A/B", refusing to relax a failing test ("keep test unchanged, do not claim all tests green"). — Source: `QW/GIT_HISTORY.md` "perf(cuda): fuse verify RMSNorm and M32 packing", `G53/GIT_HISTORY.md` "Batch GLM53 attention projections and DFlash compute".
- Human-in-the-loop traces: "User selects aligned implementation as canonical production baseline"; "acceptance after authorized restart"; "no new GPU benchmark run per user request"; "Not pushed."; policies such as "Keep documentation and tests local; track runtime code and required assets only". — Source: `G53/GIT_HISTORY.md`; `QW/SAMPLING.md`; `G52/GIT_HISTORY.md` "metrics: surface MTP decode_steps...".
- Root README framing: "People set the goals. The agent adapts the implementation" — understand target, build on a related implementation and its history, optimize jointly, measure and iterate; powered by "GA (GenericAgent)". — Source: `ROOT/README.md` ("How it works").

### Inferences
- The development history is treated as the transferable asset: new instances start from an existing tree plus its log, and commit messages cite donor commits. This matches the README claim that "the adaptation process is general-purpose; the resulting engine is specialized".
- The gates (bitwise equality vs previous kernel, fixed-prompt semantic suites of 8 questions, token-hash comparisons) are regression detectors, not quality benchmarks; the logs themselves say so repeatedly. Model-quality equivalence to a reference implementation (HF) is only partially established (QW has "three HF prefixes"; G53 says HF parity "unverified").
- Nothing in the files states how much human effort or wall-clock time was involved or which LLM drove the agent; history entries carry no timestamps (a few dates appear inline: 2026-08-14 for G52 B2Q6 tests, 2026-09-09/10 for Qwen CUDA work, 2026-09-29 for sampling).

### Gaps
- Commit hashes, authorship and timestamps are stripped from GIT_HISTORY.md, so cadence and the human/agent split cannot be quantified from the local files (the clone is shallow).
- Referenced evidence directories (`/mnt/data2/kw/...`, `/data/ljq/cuda_reference_evidence/...`, `docs/*.md` reports) are not in the repository, so the recorded numbers cannot be audited from the clone.
