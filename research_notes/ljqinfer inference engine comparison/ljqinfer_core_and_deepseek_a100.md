# ljqinfer core documents and the two DeepSeek implementations for 8xA100 (source-code research)

Scope and method: local read-only clone at `/home/user/lsdefine/ljqinfer` (single shallow commit `0c320f7 "Sync dsv41f-a100 archive to 6b52bb8: top-p nucleus verify sampling"`). Nothing was executed. All "sources" are local file paths; line numbers refer to the files in that clone.

Path abbreviations used below:
- `ROOT` = `/home/user/lsdefine/ljqinfer`
- `V41` = `ROOT/ljqinfer-dsv41f-tp8-a100-nvlink-sm80` (DeepSeek-V4.1-Flash, 8xA100)
- `V4` = `ROOT/ljqinfer-dsv4f-0731-tp8-a100-nvlink-sm80` (DeepSeek-V4-Flash-0731, 8xA100)
- `V41/GIT_HISTORY.md:N` = line N of the V4.1 development log (262 commit messages, 4,398 lines, 186 KB). The V4 log (`V4/GIT_HISTORY.md`, 1,547 lines, 56 KB) is cited by commit subject because it has no hashes or stable anchors.

Important reliability caveats that apply to everything below:
- The instance directories are source snapshots imported from a private machine ("node09"). `V41/IMPORT.md` states that the import verified only source bytes, Python syntax and the V4 file dependency; it did NOT rebuild CUDA, run GPU inference or re-measure speed, and "historical performance numbers are not a re-acceptance of this snapshot; this is a machine-specific source snapshot, not a zero-config installer".
- `V41/README.md` is a stale early-stage document (it says "GPU graphs ... are not implemented", "No worker queue, continuous batching or decode loop yet", "Generation/DSpark decode workers are not integrated"). `V41/IMPORT.md` explicitly says these "not integrated" statements must be read together with later commits. The code and GIT_HISTORY are the authoritative record; where README and code disagree I follow the code.
- `V4` has no README at all; its only prose is GIT_HISTORY.md, code comments and `start_tp8_service.sh`.
- All performance numbers are self-reported by the developing agent in commit messages. Many are single-run or small-sample.

---

## 1. Top-level documents: README.md and PRINCIPLES.md

### Takeaway
ljqinfer is positioned as an "agent-driven" project in which a general-purpose agent (GenericAgent) produces a separate, hard-specialized engine per (model, hardware) pair; the repo ships 7 such engines for 5 models. Headline DeepSeek/A100 figures: V4.1-Flash 12,500 tok/s prefill, 16.14 ms/step B1, 29.93 ms/step B4, 191 tok/s single-stream decode; V4-Flash 8,018 / 25.80 / 45.01 / 125.

### Cited Findings
- Tagline and positioning: "Specialized performance. Evolving capabilities. An agent-driven inference engine project for DeepSeek, GLM, and Qwen on NVIDIA A100/A800 and Ascend 910B3 ... the agent adapts and optimizes kernels, memory management, and execution for each model, machine, and workload." "The adaptation process is general-purpose. The resulting engine is specialized." Powered by GA (GenericAgent, github.com/lsdefine/GenericAgent); MIT license. — `ROOT/README.md:1-13`
- "5 models · 7 specialized implementations · NVIDIA GPUs and Ascend NPUs". — `ROOT/README.md:19`
- Performance table (B1/B4 = batch 1/4; "Decode TPS shows average single-stream generation performance"): — `ROOT/README.md:21-31`

| Model | Hardware | Prefill tok/s | B1 ms/step | B4 ms/step | Decode tok/s |
|---|---|---|---|---|---|
| GLM-5.2 | 8xA100 | — | 43.17 | 110.12 | 42 |
| DeepSeek-V4-Flash | 8xA100 | 8,018 | 25.80 | 45.01 | 125 |
| Qwen3.8-27B | 4xA800 | 5,696 | 23.74 | 40.43 | 160 |
| Qwen3.8-27B | 4x910B3 | 7,031 | 28.29 | 45.09 | 160 |
| GLM-5.3 | 8xA100 | 5,583 | 43.73 | 96.00 | 70 |
| DeepSeek-V4.1-Flash | 8xA100 | 12,500 | 16.14 | 29.93 | 191 |
| DeepSeek-V4.1-Flash | 8x910B3 | 8,707 | 35.08 | 75.03 | 114 |

- Step-timing definitions differ per row: "decode graph replay for DeepSeek-V4; ... fixed-width decode for V4.1 on A100". V4 row comes from history entry `amdahl (stop-service, MAXSEQ=65536)`; V4.1 row from entry `A/B, fixed-width batches`. — `ROOT/README.md:33-46`
- Context-length detail: DSV4F-0731 prefill 8,018 @12K and 6,969 @160K; B1 decode 28.531 ms @51K and 33.2 ms @160K. DSV41F prefill "~12,500 @21,212 / 26,012 tokens, later worker records; 10,665 @36K, earlier test"; B1 decode "15.950, later B1 fixed-width test; 15.875, earlier model-host test". — `ROOT/README.md:55-63`
- Output throughput and draft acceptance: DSV4F-0731: 633–1,785 output tokens/request, 2.566 mean accepted drafts/step, measured 125.48 tok/s (estimated 124.97). DSV41F short generation (64 tokens, 5 runs): 4.727 accepted drafts/step, 373.69–375.03 tok/s (est. 360.77). DSV41F long generation (519 tokens, 1 run): 2.065 accepted drafts/step, 191.09 tok/s (est. 193.08). Formula: "Estimated TPS = 1000 / step time (ms) x (1 + mean accepted drafts per step)", using baseline step times 28.531 ms (V4) and 15.875 ms (V4.1). — `ROOT/README.md:65-80`
- Service throughput: "DSV41F · 41 production requests: 165–344 [tok/s]; 218.9 with a warm 128K cache; Revision 298a7ad; 2.77–5.76 tokens/step including the anchor". — `ROOT/README.md:82-88`
- "How it works" (4 steps): 1) Understand the target (model structure, accelerator and host memory, compute, transfer bandwidth, interconnects; set latency/throughput/context goals); 2) Build on experience (start from a related implementation and its development history); 3) Optimize jointly (quantization, memory offloading, multi-level caches, parallelism, batching; rewrite kernels, data layouts, communication, scheduling); 4) Measure and iterate (validate correctness and end-to-end gains, integrate, profile next bottleneck). "People set the goals. The agent adapts the implementation." — `ROOT/README.md:92-103`
- "Capabilities": "DeepSeek implementations use MTP / DSpark"; "SM80 implementations for A100/A800 specialize low-bit computation, sparse attention, and communication for newer models"; "DeepSeek-V4.1 combines global KV storage, short-tail replay, and shared prefixes to restore local-window and compressed state and reuse conversation branches." — `ROOT/README.md:105-121`
- Implementation table: DeepSeek-V4-Flash-0731 = "8xA100 NVLink · TP8 · FP8 / FP4 mixed weights · MTP / DSpark"; DeepSeek-V4.1-Flash·A100 = "8xA100 NVLink · EP8/TP8 · FP8 / FP4 · image input · DSpark". — `ROOT/README.md:127-142`
- PRINCIPLES.md (Chinese; my translation). Motto: "What is general is the adaptation/optimization process; what runs is dedicated code for a specific model, hardware and environment." Six principles: (1) Specialize and reuse — start from the closest instance, inherit code and optimization experience; protocol/logging reused as-is. (2) Contracts first — "server owns protocol, strategy owns scheduling, model owns execution and state, ops owns computation." (3) One source of truth for state — `past` denotes the consumed prefix; chunking, caching, speculative commit and rollback obey the same semantics; slot and KV ownership explicit. (4) Dynamic scheduling outside, static compute inside — allocation, conversion and graph building are front-loaded; changes are expressed through persistent device buffers, positions and masks to cut hot-path syncs and copies. (5) Go deep into compute for speed — prefill and decode optimized separately; operators, layouts, fusion and communication may all be rewritten; speculative decoding targets effective output throughput. (6) Single production path — candidates are validated on a separate bench and replace the old implementation when they win; independent references are kept; failures are recorded in Git messages. — `ROOT/PRINCIPLES.md:1-11`
- PRINCIPLES "continuous optimization" loop: measure the current critical path -> pick the bottleneck by payoff -> consult existing instances and history -> implement candidate -> verify correctness and end-to-end gain -> replace, commit, measure the next. "Screen with leaf or single-layer experiments first ... compare on the same machine and config ... a leaf speed-up must be realized at whole-model level." — `ROOT/PRINCIPLES.md:13-17`
- PRINCIPLES "common pitfalls" (12 items), e.g. "measured the old code" (check .so fingerprints and candidate call counts), "the probe changed the timing" (separate attribution from official timing; interleaved multi-round A/B), "micro-benchmark fast, whole model slow", "slow communication is actually waiting" (check per-rank arrival times, CPU/NUMA affinity), "implicit syncs hide in return values" (`.item()`, `.tolist()`), "graph capture froze dynamic state" (pointers, host scalars, branches), "the reference itself drifts" (do A/A first; reduction order and quantization error can flip top-k), "acceptance passed but the candidate was never executed" (inject an error to confirm the comparator catches it), "high accept != fast", "one failure becomes a permanent taboo" (conclusions bound to the shape/hardware/implementation of the time). — `ROOT/PRINCIPLES.md:19-32`

### Inferences
- The README's V4.1 "B1 16.14 / B4 29.93" is taken from one specific commit's A/B table (`V41/GIT_HISTORY.md:4115-4117`); the very next commit already reports 15.95 / 29.32 (`V41/GIT_HISTORY.md:4143-4144`), which is where the "15.950 later B1 fixed-width test" comes from. So the headline table is slightly conservative relative to the final log state.
- The 10,665 tok/s "@36K earlier test" matches `36005 tokens / 3.376 s` from the cold-prefix-cache commit (`V41/GIT_HISTORY.md:2564`); the README does not show the derivation.

### Gaps
- The README's decode-throughput inputs for the DeepSeek rows (V4: 28.531 ms @51K, 2.566 accepted, 125.48 tok/s; V4.1: 191.09 tok/s / 2.065 accepted for the 519-token run, 373.69–375.03 tok/s for the 64-token runs) do not appear in either instance's GIT_HISTORY.md (grep found no match). They must come from request logs that are not in the repo, so they cannot be traced to a commit.
- No hardware details beyond "8xA100 NVLink" in the top-level docs (the logs say A100 80 GB, 128 CPU cores / 2 NUMA nodes, host "node09").
- Benchmark prompts/workloads for the headline numbers are not published in the repo.

---

## 2. Language/stack, dependencies and codebase size

### Takeaway
It is not a from-scratch C++ engine: each instance is a Python/PyTorch program (one `torchrun` process per GPU) that uses PyTorch as tensor runtime, allocator, CUDA-graph host and NCCL binding, and replaces almost every hot operator with hand-written CUDA C++ kernels (JIT-compiled through `torch.utils.cpp_extension.load` for `sm_80`) and Triton kernels; cuBLAS (via `torch.mm`) and vendored CUTLASS are still used for dense/grouped GEMMs. There is no dependency on vLLM, TensorRT, llama.cpp or ONNX.

### Cited Findings
- V4.1 declared dependencies: `torch, fastapi, uvicorn, anyio, requests, tokenizers, safetensors, numpy, sympy, Pillow`; Python >= 3.10; tests need `pytest, httpx`. — `V41/pyproject.toml`
- CUDA kernels are compiled at first use by `torch.utils.cpp_extension.load(...)` with `TORCH_CUDA_ARCH_LIST=8.0` and flags `-O3 --use_fast_math -lineinfo -DDSV4_NO_PYBIND -I<cutlass>`; build output goes to `ops/.build`. — `V4/ops/build.py:1-40`; `V41/ops/decode/v4k.py:18-34`; `V41/ops/prefill/fast_allreduce.py:14-21`
- Triton is used for 15 V4.1 kernel modules (e.g. `ops/decode/hc_pre.py`, `route_gate.py`, `attn_ids.py`, `cand_blocks.py`, `cand_select.py`, `live_index.py`, `argmax.py`, `sampling.py`, `quant_fused.py`, `fold_fused.py`, `publish.py`, `ops/prefill/hc_mix.py`, `expand.py`, `residual.py`). — grep `import triton` over `V41` (29 import lines, 15 files)
- CUTLASS headers are vendored (802–803 files, ~27 MB) only for the SM80 BF16 grouped GEMM used by prefill MoE: `GemmGrouped` with `cutlass::bfloat16_t` elements and `float` accumulator. — `V4/ops/prefill_moe_cutlass_gemm.cu:1-28`; `V41/ops/prefill/cuda/prefill_moe_cutlass_gemm.cu:1-28`; V4 history "ops: vendor cutlass in-tree, drop dependency on sibling checkout"
- NCCL is used through `torch.distributed` (`dist.init_process_group('nccl', ...)`), plus a separate Gloo group for the CPU control plane. — `V41/strategy/decode_worker.py:747-762`
- Model weights are read with `safetensors`; tokenization with `tokenizers`; the HTTP layer is FastAPI/uvicorn. — `V41/model/checkpoint_weights.py:1-17`; `V41/server/server.py:16-17,431-432`
- Codebase size, own code only (vendored CUTLASS excluded; counted with `wc -l`):
  - V4.1: model 4,681 py; ops 3,626 py + 3,361 CUDA/C++ (23 `.cu`, 1 `.cpp`, 1 `.h`); server 2,796 py; strategy 1,620 py; tests 5,215 py + 279 cu; review scripts 400 py. Roughly 12.7k lines of engine Python + 3.4k lines CUDA/C++ (non-test). 155 `.py` files total.
  - V4: model 4,445 py (of which `arch.py` 1,328, `model_api.py` 1,045); ops 1,544 py + 4,671 CUDA (8 `.cu`; `dsv4_wgemm.cu` alone is 2,618 lines); server 2,396 py; strategy 1,845 py; bench 5,693 py; tests 603 py. 103 `.py` files.
- V4.1 is not self-contained: `V41/ops/decode/v4k.py:13-15` hard-codes `_DIR = Path('/mnt/data/kw/ljqinfer_dsv4f_tp8/ops')` and compiles seven V4 sources (`dsv4_wgemm.cu`, `prefill_moe_cutlass_gemm.cu`, `sparse_attn_paged.cu`, `paged_io.cu`, `compressor_tail.cu`, `index_score.cu`, `peer_ar_ipc.cu`). IMPORT.md confirms: "Copying only this instance directory without the old-repo dependency cannot fully build decode"; 811 borrowed files are SHA256-identical to `V4/ops/`. — `V41/IMPORT.md`; `V41/V4_DEPENDENCIES.json`
- Many absolute paths are baked in: weights `/mnt/data/kw/models/DeepSeek-V4.1-Flash`, weight cache `/dev/shm/ljqinfer_dsv41f`, V4 working dir `/mnt/data/kw/ljqinfer_dsv4f_tp8`, V4 cache `/dev/shm/ljq_dsv4f_tp8`. — `V41/strategy/decode_worker.py:60-61`; `V41/model/checkpoint_weights.py:17`; `V4/start_tp8_service.sh`; `V4/model/config.py:10-11`

### Inferences
- "Custom engine" here means custom model code + custom kernels on top of PyTorch's runtime, not a standalone binary. The share of hot-path time still inside library kernels is material: the V4.1 100%-coverage ledger attributes 3.62 ms of a 17.04 ms step to cuBLAS dense GEMM and 0.67 ms to cuBLAS `splitKreduce` (`V41/dsv41_review/decode_findings.md:129-166`).
- Triton is not listed in `pyproject.toml`; it is presumably pulled in as a PyTorch dependency. (Inference; not stated.)

### Gaps
- No pinned versions (PyTorch, CUDA toolkit, NCCL, Triton) anywhere in either instance. V4's launcher shows Python 3.13 under Anaconda and a private NCCL at `/mnt/data/kw/.local/nccl/lib` (`V4/start_tp8_service.sh`), but no version numbers.
- No Dockerfile, CI or lockfile.

---

## 3. Tensor parallelism across 8 GPUs ("tp8"), what "nvlink" implies, and what "sm80" means in the kernels

### Takeaway
"tp8" = eight single-GPU PyTorch processes under `torchrun`, each holding a 1/8 shard of every large projection and (in the final design) a 1/8 slice of every MoE expert's intermediate dimension, with one all-reduce after attention and one after MoE in every layer. "nvlink" is exploited by replacing NCCL for decode-sized messages with a custom one-shot peer-to-peer all-reduce over CUDA-IPC-shared buffers (every GPU reads all seven peers' buffers directly across the NVLink mesh). "sm80" means the kernels assume Ampere: BF16 tensor-core MMA (`mma.m16n8k16`), no native FP8/FP4 arithmetic, so FP8/FP4 checkpoint weights are either dequantized once to BF16 or unpacked by hand-written bit manipulation inside kernels.

### Cited Findings
**Process model**
- Launch: `torchrun --standalone --nproc-per-node=8 -m strategy.decode_worker` (V4.1) / `torchrun --nproc_per_node=8 -m server.engine_server` (V4). "Rank 0 serves the localhost RPC (port 62001) on a uvicorn thread and drives the ranks from its main thread; every rank runs the same prefill -> spec decode rounds, so the emitted tokens are replicated and only the request header travels over a dedicated CPU Gloo group." — `V41/strategy/decode_worker.py:1-13`; `V4/start_tp8_service.sh`
- Each rank does `torch.cuda.set_device(rank)`, `dist.init_process_group('nccl', timeout=30 min)` and creates a Gloo control group with a 365-day timeout ("idle workers must not wait in the GPU collective group"). — `V41/strategy/decode_worker.py:747-762`. Origin of that design: V4 engine "died twice" because idle workers parked in an NCCL broadcast were killed by the 600 s watchdog — V4 history "Engine robustness: gloo control plane + admission validation".
- Control plane is an opcode header `[op, arg, n_rows, temperature-milli, *row_ids]` (ops OPEN/STEP/CLOSE/STOP/IMAGE) broadcast by rank 0; other ranks are "interpreters". — `V41/strategy/decode_worker.py:48-53`. Cancellation is polled every 4 rounds because the Gloo broadcast cost 0.73 ms/round (32K step 27.47 -> 27.04 ms). — `V41/GIT_HISTORY.md:2046`
- CPU pinning: each rank is pinned to a private CPU slice on the NUMA node that owns its GPU (GPU0-3 -> node0, GPU4-7 -> node1); measured 21.0 -> 20.6 ms (short) and 23.96 -> 23.6 ms (32K) per step. — `V41/strategy/decode_worker.py:644-661`; `V41/GIT_HISTORY.md:2191`; `V41/dsv41_review/rank_skew_finding.md:47-57`

**Weight sharding**
- V4.1 placement rules (`placement()`): `embed.weight`, `head.weight`, DSpark markov head are TP over the vocabulary axis; norms and small vectors replicated; attention/shared projections TP on explicit axes; routed experts are "TP8 over the expert intermediate dim: gate/up keep whole rows, down splits its reduction columns. Every rank owns every expert, so token routing can never skew per-rank work; the cost is one extra all-reduce of the down projection". Engram embedding tables are `host` (CPU only). — `V41/model/weights.py:10-60`
- V4.1 started as "EP8/TP8" (48 routed experts per rank, expert parallel) and was converted to pure TP8 expert sharding (all 384 experts on every rank, local intermediate width 2304/8 = 288): `V41/GIT_HISTORY.md:738-776`. That conversion also uncovered a bug: "routing still subtracted rank*n_routed_experts, so every slot was dropped on ranks 1-7 and 7/8 of the MoE never ran" (`V41/GIT_HISTORY.md:789-790`). The directory name and README still say "EP8/TP8".
- V4: heads split 64/8 = 8 per rank (`LOCAL_H = N_HEAD // TP`), routed and shared expert width 2048/8 = 256 per rank. — `V4/model/config.py:24,60-61`
- V4 replicates the full embedding table on every rank to avoid an all-reduce in embed (B1Q8 40.12 -> 39.95 ms). — V4 history "decode: replicate full embedding table per rank"

**All-reduce / "nvlink"**
- V4.1 `FastAllReduce` ("One-shot NVLink all-reduce for decode-sized activations"): each rank `cudaMalloc`s a buffer (8 KB of flags + 1 MB payload), exports it with `cudaIpcGetMemHandle`, exchanges handles with `dist.all_gather_object`, and opens peers with `cudaIpcOpenMemHandle(..., cudaIpcMemLazyEnablePeerAccess)`. The `oneshot_ar` kernel (16 blocks x 256 threads) copies the local BF16 vector into its own shared buffer, does `atomicAdd_system` on each peer's flag word, spins with `__nanosleep(64)` until all peers have published, then reads all eight buffers, sums in FP32 and rounds to BF16. Monotonic counters instead of flag resets make it CUDA-graph replay-safe. Eligibility: BF16, contiguous, numel % 8 == 0, <= 1 MB, else NCCL. — `V41/ops/prefill/fast_allreduce.py:1-52`; `V41/ops/prefill/cuda/fast_allreduce.cu:1-134`; wiring in `V41/model/prefill_build.py:26-45`
- Rationale in the kernel header: "With eight GPUs on a full NVLink mesh the cheap shape is one shot ... Each rank moves 8x more bytes than a ring would, but 8 x 61KB over NVLink is far below the latency floor". — `V41/ops/prefill/cuda/fast_allreduce.cu:1-14`
- Measured: isolated 8-rank bench 24.1 us vs NCCL 34.75 us at 61 KB (10 KB: 15.2 vs 25.3 us); but in the live 384K service only ~0.3 ms/step ("at the edge of run-to-run noise ... the all-reduce is not the lever the profile implied. Kept because it is strictly faster"). — `V41/GIT_HISTORY.md:2082-2100`
- Peer read order is rotated (`p.b[(rank + q) % world]`) because "every rank used to read rank0's buffer first, making it an eight-way NVLink hot spot"; ~0.3 ms/step. — `V41/ops/prefill/cuda/fast_allreduce.cu:66-71`; `V41/dsv41_review/decode_kernel_ledger.md:45-50`
- Before the custom kernel, NCCL was tuned: `NCCL_ALGO=allreduce:tree` set in `model/__init__.py` because Ring needs 2(N-1)=14 serialized hops; AR-only bench 36.05 -> 24.01 us per all-reduce (3.00 -> 2.00 ms/step), engine B1Q6 22.631 -> 21.983 ms. NVLS and CollnetChain "unsupported (no collnet for bf16)". Must be scoped `allreduce:tree` or AllGather aborts. — `V41/model/__init__.py:1-5`; `V41/GIT_HISTORY.md:1338-1360`
- Collective counts: ~83–89 all-reduces per decode step ("40 layers x 2, plus draft"); they cannot be merged because "RMSNorm between the attention and MoE reductions is non-linear". Steady-state cost 2.4–2.5 ms/step = 11.7% of the step, ~27 us per 61 KB message, "close to done". — `V41/dsv41_review/decode_kernel_ledger.md:65-69`; `V41/dsv41_review/rank_skew_finding.md:24-45`
- V4 has two peer all-reduce kernels over cudaIpc mailboxes: `peer_ar_ipc.cu`/`ops/peer_ar.py` (two-shot reduce-scatter + broadcast for the fixed `[8, 7168]` FP32 hidden vector) which is hard-disabled (`_ENABLED = False`) after it "measured slower (36.32ms vs 35.38ms nccl)" and was unvalidated; and `peer_ar_rows.cu` (one-shot, live-prefix all-reduce of indexer scores), enabled by default, which cut B1 at 393K from 27.02 -> 25.68 ms (NCCL bucket 6.55 -> 3.60 ms). — `V4/ops/peer_ar.py:1-25`; `V4/ops/peer_ar_rows.py:1-20`; `V4/ops/peer_ar_rows.cu:1-20`; V4 history "fix(peer_ar): default to NCCL" and "peer_ar_rows: IPC row-limited all_reduce for indexer scores"
- Prefill uses NCCL (messages are bandwidth-bound): BF16 instead of FP32 all-reduce (halves payload), `reduce_scatter` + `all_gather` for index-score tiles, and one BF16 MoE sum per layer (per-layer reduce traffic 500 MB -> 125 MB). — `V41/GIT_HISTORY.md:557-561, 602-608, 657-663`

**"sm80" concretely**
- `TORCH_CUDA_ARCH_LIST=8.0` and `nvcc -arch=sm_80`. — `V4/ops/build.py:4`; V4 history "ops: vendor cutlass in-tree"
- No FP8 tensor cores: "`__nv_cvt_fp8x2_to_halfraw2` is software-emulated on sm_80, must hand-write the bit ops: `bits = ((u & 0x007F007F) << 7) | ((u & 0x00800080) << 8)` then `__hmul2(..., 256.f)`; E8M0 scale likewise via `__int_as_float(e << 23)` instead of exp2f." — `V41/dsv41_review/decode_findings.md:81-86`
- "A100 (sm_80) triton has no float8e4nv cast, so E2M1/E4M3 are emulated in fp32" (with two rounding traps documented: Triton folds the magic-number RNE and lowers `/` to `div.approx`). — `V41/GIT_HISTORY.md:1231-1239`
- FP4 expert weights are unpacked in-kernel: "PRMT byte assembly for e2m1 to bf16 with no shared LUT, `__hfma2` pair accumulation, and gate/up fused so x is read once and SiLU is folded in"; E8M0 scale is "a bare fp32 exponent field: 2^(v-127) == bits (v << 23)", one scale per 32-element group. — `V41/ops/decode/cuda/moe_decode_fp4.cu:1-28`; `V41/GIT_HISTORY.md:1080-1082, 1167-1193`
- Attention kernel: "1 block = 1 token, 8 warps, TILE=32 keys staged in shared, V == K (latent MLA), online softmax with a sink denominator", DIM 512, tensor-core MMA. — `V41/ops/decode/cuda/sparse_attn_paged.cu:1-27`
- Conclusion recorded by the agent after three failed attempts at FP8-direct GEMM: "A100 is sm_80, no FP8 hardware, E4M3->BF16 must go through the ALU ... FP8 path's practical bandwidth ceiling 746 GB/s vs BF16 1510 GB/s ... On Hopper and later (native FP8 mma) this conclusion reverses." — `V41/dsv41_review/decode_findings.md:89-114`

### Inferences
- "nvlink" in the directory name is a topology assumption (full NVLink mesh, 12 links per A100 — the log calls it "8xA100 NV12") that the one-shot all-reduce and the rank-0 cold-cache broadcast depend on. The Qwen/A800 sibling is labelled "PCIe" in the README table, which is consistent with the suffix naming the interconnect the communication code was tuned for.
- World size 8 is hard-coded in kernel structs (`unsigned* f[8]`, `LJQ_MAX_SLOTS 8`) and Python (`WORLD = 8`, `if not 0 <= rank < 8`), so a different GPU count would require code changes.

### Gaps
- No explicit statement of whether NVLink peer access is verified at startup; failure behaviour on a non-NVLink box is not documented.
- No multi-node support in either A100 instance.

---

## 4. Decode: speculative decoding (MTP/DSpark), verify, CUDA-graph replay, fixed-width batches, KV layout, max sequence length

### Takeaway
Every decode "step" (round) verifies a fixed window of Q tokens (V4: Q=8; V4.1: Q=6 = 1 confirmed + 5 drafts) through the full backbone as one replayed CUDA graph, counts on-device how many draft tokens match what the backbone itself samples, commits that prefix, and replays a second CUDA graph containing the model's own 3-layer DSpark/MTP drafter to propose the next window. Batching is "fixed-width": one pre-captured graph pair per batch width 1..4, with slots addressed through a refillable row map. KV state is a paged pool of compressed latent rows plus small per-layer sliding-window rings, sized for up to 1M positions.

### Cited Findings
**Model facts that drive the design (V4.1 config)**
- 40 layers, dim 5120, 64 heads, 384 routed experts (top-6) + 1 shared, `moe_inter_dim` 2304, vocab 129,280, sliding window 128, `kv_source_layers` [2, 8, 14, 20], `index_source_layers` [2,8,14,20,24,28,32,36], `index_topk` 512, `hc_mult` 4 (hyper-connection streams), Engram layers [1, 14] (n-gram hash tables, `engram_vocab_size` 16,000,000), `dtype: fp8`, `expert_dtype: fp4`, `n_mtp_layers` 3, `dspark_block_size` 5, `dspark_target_layer_ids` [37,38,39], `dspark_markov_rank` 256, 128 DSpark experts top-3, a 32-layer vision tower. — `V41/model/v41_config.json`
- V4: 43 layers, dim 4096, 256 routed experts top-6, compress ratios alternating 4 / 128 per layer, `index_n_heads` 64, DSpark targets layers (40,41,42). — `V4/model/args_dsv4.py`

**Drafter (DSpark = the model's native MTP head)**
- Semantics transcribed from the official reference `inference/model.py`: target-layer hiddens of layers 37–39 are concatenated to [T, 15360], projected; draft ids = [last confirmed token, noise token x 4]; three DSpark attention layers over a 128-row ring + 5 draft rows where "all 5 draft queries share the same visible set, non-causal (drafts see each other, semi-AR)"; then a Markov head chains positions (`logits[:,i] += bias(out_ids[:,i])`), and a confidence head scores each position. "B1Q6 = 1 confirmed token + 5 drafts = verify 6 positions per step." — `V41/dsv41_review/dspark_design.md:6-44`
- `WINDOW = 6` in V4.1; `SPEC_Q = 8` in V4. — `V41/strategy/decode_worker.py:63`; `V4/model/model_api.py:99`

**Verify + accept (V4.1 `SpecDecoder`)**
- Captured verify body: `out = model.forward(rows, past, slot=slots, ...)`; `greedy = top_p_rows(out.logits, tempv).view(b, w)`; `keep = (qin[:, 1:] == greedy[:, :-1]).cumprod(1).sum(1)`; returns `keep + 1`. I.e. a draft at position q+1 is accepted iff it equals the token the backbone samples at q, and acceptance is a prefix match. — `V41/model/spec_decode.py:155-168`
- Round sequence in `step_gb`: reserve KV pages on host (`past.ensure`) -> refill row map, query rows and per-row temperatures (pinned mirrors) -> stage Engram rows on host -> `graph.replay()` (verify) -> one pinned non-blocking D2H of `keep` + `greedy` and one stream sync -> `model.commit(acc)` -> advance device cursors `pos_dev` -> `d['graph'].replay()` (seed + draft graph) -> build host-side token lists. — `V41/model/spec_decode.py:308-420`
- Graphs: `torch.cuda.CUDAGraph()` captured under `torch.inference_mode()` with `capture_error_mode='thread_local'` after two warm-up runs. — `V41/model/spec_decode.py:170-180, 249-251`
- All batch widths are captured before serving (`for b in range(1, MAX_BATCH+1): spec.capture_b(...)`), and a missing width at replay is a hard error ("Capturing here would stall every request aboard"). Before this, a cold concurrent burst was slower than serial (3.24 s vs 1.89 s); after: 1.62 s vs 1.86 s (1.15x). — `V41/strategy/decode_worker.py:596-607`; `V41/model/spec_decode.py:317-324`; `V41/GIT_HISTORY.md:3598-3616`
- "verify graph: one graph per batch width, not per slot": the slot->row map is a buffer at a fixed address refilled before each replay, so graphs are keyed by width only. — `V41/GIT_HISTORY.md:3310-3330`
- Ordering trick: the drafter replay is launched before host-side commit bookkeeping so "commit host work overlaps the GPU"; 22.68/23.00 -> 21.19/21.28 ms/round (~-6%). — `V41/GIT_HISTORY.md:1835-1853`

**Making a graph replayable at a moving position ("dynamic outside, static inside")**
- Device-resident position ABI: the cursor lives on device (`scratch.pos_t`, `past.pos_dev[slot]`) and kernels derive `total = pos[0] / ratio` themselves; cost +0.3 ms (15.937 -> 16.237). — `V41/GIT_HISTORY.md:1648-1673`
- Engram rows (host n-gram hash + gather from a ~100 GB mmapped table) are staged into a persistent device buffer before the replay. — `V41/GIT_HISTORY.md:1679-1695, 2417-2436`
- Bug class repeatedly hit: frozen host state in captures. Examples: graph path scored "MATCH 9/64" until positions were derived from the device cursor (`V41/GIT_HISTORY.md:1701-1718`); two Engram layers sharing one pinned staging buffer made replayed logits "off by 22.4" (`V41/GIT_HISTORY.md:1038-1043`); a Python dict cache keyed on a graph-stable buffer "cost roughly 10% of the accepted tokens while looking like a speedup on the step timer" (`V41/dsv41_review/decode_glue_findings.md:25-37`).
- Speculative writes: the verify window's rows are written into the ring inside the graph (`ring = WINDOW_TOKENS + DECODE_BAND = 144`, SWA span 128, `DECODE_BAND = 16`); "rows it can clobber are always older than the SWA span, so a rejected window leaves visible state untouched"; commit only moves the cursor. commit 3.4 -> 1.25 ms/round. — `V41/model/past.py:26-34,70`; `V41/GIT_HISTORY.md:1752-1764`
- Partial accept reuses staged compressed rows instead of recompressing (commit 5.5 -> 3.4 ms/round). — `V41/GIT_HISTORY.md:1737-1746`

**Sampling in verify ("top-p nucleus verify sampling", the final commit)**
- History: greedy verify "made the model loop" -> Gumbel-max at request temperature with the drafter proposing at the same temperature (`V41/GIT_HISTORY.md:4293-4305`) -> repetition damping (acceptance fell from ~4.1 to ~3.2 tokens/step; `:4310-4326`) -> free-allowance damping (`:4331-4343`) -> final: "Draw verify tokens from a p=.95 nucleus and drop the repetition damping ... The tail of a 129k vocabulary is wide enough that an untruncated draw eventually lands on a token nothing supports, which is the malformed tool call; a bare argmax is narrow enough to cycle. The nucleus is both bounds at once, and it is what the Ascend deployment has been serving." (`:4378-4398`)
- Implementation: full-vocabulary ascending `torch.sort`, softmax + cumsum, `searchsorted` at (1-p)*total for the cut, then at the rescaled uniform draw; `TOP_P = 0.95` is a constant ("Not a knob: a request asks for a temperature, never for a different tail"); temperature <= 0 returns the lowest-id argmax. All TP ranks draw the same number without communication because the RNG seed is a device counter advanced once per call and logits are already gathered to full vocabulary. — `V41/ops/decode/sampling.py:1-112`
- V4 uses a different nucleus: `TOP_P_WINDOW = 1024` (nucleus found inside the top-1024 logits; full sort measured 1.4 ms vs 0.33 ms for top-k-1024 at B1Q8), default T=1.0, top_p=0.95; temperature > 0 uses Gumbel noise broadcast from rank 0. — `V4/model/arch.py:1282-1293`; V4 history "sampling: fixed policy T(default 1.0) + nucleus top_p=0.95" and "spec path for temperature>0"

**Batching: "fixed-width batches", B1/B4**
- `MAX_BATCH = 4` "rows aboard at once: KV slots and the widest verify graph". — `V41/strategy/decode_worker.py:62`
- Scheduler = "bus route" on rank 0: `pickup` blocks for the first job, waits `BOARD_GRACE_S = 0.10` s so simultaneous requests board together, then steps all riding rows one round; new requests board only when the bus is empty or every `BOARD_EVERY = 128` rounds, because "boarding costs a prefill, and a prefill run mid-ride freezes every row aboard". Finished rows leave individually; width simply changes to another pre-captured graph. — `V41/strategy/decode_worker.py:70-74, 663-745`; `V41/GIT_HISTORY.md:3802-3820`
- Batched kernels address state through `qwin` (rows per request) and a request->pool-row `rowmap`, with stride-0 collapse for the single-request case so "B=1 takes exactly the same path as B=8 -- no batched variant, no fallback". — `V41/ops/decode/cuda/sparse_attn_paged.cu:1-13`; `V41/GIT_HISTORY.md:2690-2716, 2744-2786`
- Fixed-width step times at the README reference commit: b=1 16.14, b=2 21.02, b=3 25.85, b=4 29.93 ms; b=4 throughput 216.1 tok/s; MTP acceptance in that probe 1.12/1.34/1.41/1.27. Next commit: 15.95 / 20.67 / 25.55 / 29.32 ms, 219.1 tok/s. — `V41/GIT_HISTORY.md:4115-4120, 4143-4144`
- Why B4 is cheap: weight-bandwidth-bound parts (dense, MoE, mHC) are nearly independent of rows — cuBLAS dense over 7 decode shapes costs 91.2 us at M=6 vs 95.7 us at M=48 ("+5%"); only attention scales with batch. — `V41/dsv41_review/decode_findings.md:120-126`
- V4 batching: one multi-row CUDA graph keyed by `tuple(slots)`, dynamic boarding at 128-step safe points, FIFO `BatchScheduler` with page-budget admission. Initially B scaled almost linearly (31.9 / 85.4 / 110.0 / 146.5 ms for B=1..4) and was reduced by the "A1–A10" series to B1 26.10 / B2 33.81 / B4 46.64 ms, then 45.01 ms after the FP4 PRMT kernel. — `V4/strategy/batch_scheduler.py`; V4 history "batch step plumbing", "A1+A2" .. "A10", "moe decode fp4: merge sign bits via PRMT"

**KV cache layout and max sequence length**
- V4.1 `SlotPool`: "four shared sources plus thin per-layer rings". Only layers 2/8/14/20 own paged global KV (compression ratios 2,2,2,1; `KV_DIM = 512` latent + `INDEX_DIM = 128` index key, BF16); every attention layer (40 backbone + 3 DSpark) has a 128-token sliding-window ring. `PAGE_TOKENS = 2048`. — `V41/model/past.py:26-34, 437-438`; `V41/model/paging.py:8-24`
- Pool budget: `POOL_TOKENS = 4 << 20`; "a pool token costs 3200 bytes ... 4M pool tokens is 12.8 GB per rank, and with MAX_BATCH 4 every row can reach the full 1M the model addresses. Measured: 53.5 -> 69.4 GB of 80, step time b=1 17.17 -> 17.89 ms (+4%) for a 128x longer row". `MAX_SEQ = 1 << 20`; `row_cap = min(max_seq, n_pages // n_slots * page_tokens)`. — `V41/strategy/decode_worker.py:67-69`; `V41/model/paging.py:20-23`; `V41/GIT_HISTORY.md:3781-3798`
- V4 past: per layer a `main_kv` ring (`RING_TOKENS = 16384`), paged compressed pools `main_ckv [T//r, 512]` (r in {4,128}) and `idx_ckv [T//4, 128]`, a raw residual ring `res_x [2r, 4096]` ("the compressor is a pure function of it"), one page table shared by all layers, `PAGE_TOKENS = 2048`, `pos_dev` int32 device mirror. — `V4/model/past.py:1-40`
- V4 default captured context is 384K (393,216), lowered from 1M because step time grows with the captured `max_seq_len` (28.95 ms @1M vs 27.63 ms @384K; 73.9 -> 49.4 GB/GPU); pool 4M tokens ≈ 30.1 GiB/rank. — `V4/model/args_dsv4.py:12-25`; V4 history "engine: default captured context 1M -> 384k"
- Max output tokens: 16,384 (both). — `V41/server/server.py:32`; `V41/server/service.py:36`; V4 history "server: raise default/max output tokens to 16384"

### Inferences
- Because the verify step samples (nucleus) rather than taking argmax, acceptance is "the draft equals the sampled token"; this is not the standard lossless rejection-sampling speculative scheme — output distribution is that of the backbone's sampler given the window, and the drafter only determines how many positions of one forward pass can be reused. (Inference from `spec_decode.py:155-168`; the code does not discuss distributional exactness.)
- The module docstring "Greedy only (spec decode verifies argmax)" at `V41/strategy/decode_worker.py:13` is stale relative to the final commit (the same file imports `top_p_rows`).
- Step time is essentially independent of how many drafts are accepted; throughput = (1 + accepted)/step. This is why reported tok/s varies 165–344 on live traffic "set almost entirely by MTP acceptance (2.77–5.76 tokens/step)" (`V41/GIT_HISTORY.md:4285-4287`), and why the 64-token benchmark (4.727 accepted) reads ~374 tok/s while the 519-token one reads 191.

### Gaps
- No evidence that 1M-token inputs were actually run on V4.1 A100 ("Full-1M input not validated" — `V41/GIT_HISTORY.md:1914`). Largest V4.1 prompts mentioned: 41,020-token needle (`:3796`), 128K warm decode (`:4287`). V4: 160K (README), 64K needle gates.
- The DSpark confidence head is computed but I found no use of it to truncate the verify window; window width is fixed at 6.
- B>4 is not supported in V4.1 (`MAX_BATCH = 4`; `LJQ_MAX_SLOTS 8` in the commit kernel); the "B8Q6 outlook" in the review notes is a projection, not an implementation.

---

## 5. How prefill reaches ~12,500 tok/s (V4.1)

### Takeaway
Three things combine: (a) the V4.1 architecture only needs the first 20 "encoder" layers per prefill chunk (decoder layers 20–39 run once on the last 128 tokens, "CED finish"); (b) the per-chunk kernel path was driven from ~24.7 s to ~0.9 s for a 12,288-token chunk by roughly 25 logged kernel/communication optimizations; (c) the served 12.5k tok/s was only realized when the worker stopped cutting prompts into 2,048-token chunks and used the engine's 12,288-token ceiling.

### Cited Findings
- Structural: "`PrefillModel.forward` evaluates encoder blocks 0..19 and layer 20 global projections, retaining the last 128 encoder outputs ... It does not run decoder MoE or produce logits for every input chunk. `finish_prefill()` ... blocks 20..39 (attention AND MoE) consume those encoder outputs with bounded SWA, returning last-token logits and DSpark target hiddens." — `V41/README.md:63-73`
- The served number: "The worker passed CHUNK = 2048 ... Each piece costs about 0.118s of setup that has nothing to do with its length ... Measured at the ceiling: 21212 tokens in 1.714s and 26012 in 2.050s, both about 12.5k tok/s against 6.9k before, which is the rate the model layer computes at." Device memory 65.0 -> 71.9 GiB of 80. — `V41/GIT_HISTORY.md:4173-4192`; constant `CHUNK = 12288` at `V41/strategy/decode_worker.py:64-66`
- Chunk-time trajectory for a 12,288-token chunk, 8xA100, real weights (ms; each from the cited commit message):
  - 24,707 / 14,684 first real-checkpoint runs (cache not steady) — `:431`
  - 15,154 -> 6,157 shared FP32 sparse-attention workspace (-59%) — `:439`
  - -> 5,944 skip redundant ID sort — `:448`; -> 5,444 fused residual expansion in all blocks — `:456`; -> 5,124 bounded CUDA prep for shared projections — `:466`
  - -> 4,782 CUDA index scoring without expanded KV — `:478`; -> 4,011 stable CUDA index merge — `:497`; -> 3,709 shared routed-MoE workspace — `:514`; -> 3,611 shm weight cache + GPU Engram dequant — `:526`
  - -> 2,796 BF16 tensor-core attention + batched index scoring (score all-reduce "~36 times per layer instead of ~1150") — `:534-539`
  - -> 1,986 enable TF32 (fp32 GEMMs had been running on `ampere_sgemm` because torch defaults `allow_tf32=False`; -29%) — `:545-551`
  - -> 1,935 BF16 all-reduce — `:559`; -> 1,860 fused RMSNorm CUDA kernel — `:571`; -> 1,837 Engram host gather prefetched on a background worker — `:583`; -> 1,597 SWA workspace for all uncompressed layers (layer 1 had silently fallen back to a reference path) — `:590`; -> 1,524 cuBLAS GEMM for index scoring — `:596`; -> 1,453 one BF16 MoE sum per layer — `:602`; -> 1,403 single-pass norms — `:614`
  - -> 1,177 fused sparse latent attention tensor-core kernel (op 20.93 -> 6.10 ms; old path materialized 8 GB/layer) — `:626-637`
  - -> 1,158 fused Engram gate — `:650`; -> 1,125 row-sharded (`reduce_scatter`) score reduction — `:661`; -> 1,051 mHC gate in stored precision — `:679`; -> 909.5 fused collapse+norm (Triton) — `:695`; -> 888 fused sinkhorn gate — `:732`
  - 994 after EP8->TP8 expert resharding (a regression accepted for balance), -> 922 with device-side counting-sort routing and capturable grouped-GEMM descriptors — `:771-776, :792`
- 12,288 tokens / 0.92 s ≈ 13.3k tok/s for the encoder chunk alone, consistent with "the rate the model layer computes at" ≈ 12.5k tok/s end-to-end. (My arithmetic on logged values.)
- Earlier MoE milestone: CUTLASS BF16 grouped GEMM with on-GPU FP4 unpack took a routed layer from 623.6 -> 20.2 ms (30.9x) and full forward+finish 10,464 -> 1,918 ms at 1,024 tokens. — `V41/GIT_HISTORY.md:310-316`
- MoE kernel selection is static per phase: full chunks use CUTLASS grouped GEMM after unpack (L=12288: 16.6 ms vs 50.9 ms for fused FP4), the 128-row CED tail uses the fused packed-FP4 grouped GEMM (L=128: 4.39 vs 5.73 ms). — `V41/GIT_HISTORY.md:821-844`
- TTFT fixes on the serving path: a decode-shaped Triton GEMV was being used on prefill chunks (84% of CUDA time) — routing rows > 64 to cuBLAS cut a 7,272-token prefill from 3.5 s to 0.61 s (`:1957-1977`); dropping per-request SWA graph recapture cut a 146-token prefill 0.28 -> 0.13 s (`:3951-3962`); dropping the candidate prefilter cut CED at 36K 0.434 -> 0.084 s (`:2588-2604`).
- Cross-request prefix cache ("cold KV"): token-exact trie on host memory; only the four global source KV/index histories are stored; on a hit the last 128 tokens are replayed to rebuild the sliding windows. 36K prompt 3.376 s -> 1.449 s with 35,861/36,005 tokens cached (`:2564`), then replay of layers 20+ removed (0.7115 -> 0.2923 s; 36K hit 1.65 -> 1.33 s; `:2570-2582`). Final TTFT (stream): cache hit 0.69/0.76/0.82/0.93 s and cold 0.72/1.02/1.45/2.27 s at 4.8K/9.6K/19K/36K (`:2652-2654`). Cache is 80 GB of pooled page-locked host memory on rank 0 only, with hits broadcast to the other ranks over NVLink ("a restore crosses PCIe once instead of eight times"). — `V41/strategy/decode_worker.py:75-80, 568-585`; `V41/GIT_HISTORY.md:4206-4245`
- V4 prefill (for comparison): 797 tok/s single-process baseline -> 3,021 tok/s TP8 -> 4,014 (load-time FP8->BF16 dequant + BF16 GEMM) -> 6,511 (hyper-connection CUDA leaves) -> 7,861 @12K (TF32 for compressor GEMMs, +24%) -> 8,018 @12K (vectorized qdq128/qdq64). Cold 67K: 7,810 tok/s; 160K: 6,969 tok/s (22.95 s). — V4 history "perf gate", "step1(prefill cu)" .. "step5", "prefill: TF32 for Compressor", "ops: vectorized qdq128/qdq64", "kv pool: decouple pool size from max_batch_size"

### Inferences
- V4.1's ~1.56x prefill advantage over V4 (12,500 vs 8,018) is largely architectural: V4 runs all 43 layers on every prompt token, V4.1 runs 20 of 40 layers per token plus a fixed 128-token decoder tail. The repo does not present this comparison itself.
- The 12.5k figure is for prompts of 21K–26K tokens (2–3 chunks); short prompts are dominated by fixed setup (~0.12–0.13 s per chunk), so effective tok/s is much lower for them.

### Gaps
- No prefill throughput reported above ~41K tokens for V4.1 on A100 (README gives only 21K/26K/36K points).
- Prefill is not batched across requests in V4.1; a boarding prefill stalls all decoding rows (`prefill_stall_seconds` metric, `V41/GIT_HISTORY.md:3802-3820`). No measurement of throughput under mixed prefill/decode load beyond that note.

---

## 6. Weight format, quantization and loading

### Takeaway
Both engines consume the vendor-released mixed-precision checkpoints as-is (FP8 E4M3 dense weights with power-of-two E8M0 block scales; FP4 E2M1 routed-expert weights with one E8M0 scale per 32 elements) — no re-quantization. Because A100 cannot compute in FP8/FP4, dense FP8 weights are dequantized to BF16 (exactly) for cuBLAS/tensor cores, FP4 experts are unpacked inside custom kernels, and activation fake-quant steps of the reference model are reproduced with fused kernels. Rank-local final layouts are snapshotted to `/dev/shm` for fast restarts.

### Cited Findings
- Config: `"dtype": "fp8"`, `"expert_dtype": "fp4"`; V4: `dtype="fp8", scale_fmt="ue8m0", expert_dtype="fp4"`. — `V41/model/v41_config.json`; `V4/model/args_dsv4.py`
- "No dequant/requant" in the canonical weight ABI (`LAYOUT_ABI = 'v41-tp8moe-host-engram-v1'`); FP4 banks are `w13[E,2,I,K/2]` (gate, up merged) and `w2[E,K,I/2]` with matching E8M0 scales. — `V41/model/weights.py:1-10`; `V41/README.md:137-145`
- FP8 -> BF16 is lossless: "The E8M0 scale is a power of two and E4M3 carries three mantissa bits, so BF16 holds every value exactly -- this is a representation change, not an approximation." Decode B1Q6 28.983 -> 26.665 ms when adopted. — `V41/GIT_HISTORY.md:1199-1216`
- Later the BF16 copy was replaced for most decode projections by a packed-FP8 tensor-core GEMM: "Decode projections read the packed FP8 weights directly through an mma.m16n8k16 kernel ... half the weight bytes at the same tensor-core throughput ... The reduction order depends on the shape alone, never on how many rows board the step, so a row is bit-identical from M=1 to M=32 ... speculative acceptance rises accordingly (b=1 mtp 0.99 -> 1.45, 92.7 -> 112.7 tok/s; b=4 206 -> 217 tok/s; step 17.5 -> 17.0ms at b=1). Weights whose per-rank K is not a multiple of 128 keep the BF16 path. Freed 3.8 GiB per rank." — `V41/GIT_HISTORY.md:4029-4046` (kernel in `V41/ops/prefill/cuda/projection_workspace.cu`)
- Activation quantization of the reference model is preserved ("V4.1 FP8/K32 activation rounding and pre-w2 routing weights are preserved"); fused Triton round-trip kernels emulate E2M1/E4M3 in fp32 and are bit-exact vs the reference over 16 combos (26.665 -> 24.687 ms). In V4, removing the activation fake-quant made teacher-forced accuracy worse (55 -> 52/64). — `V41/README.md:125`; `V41/GIT_HISTORY.md:1225-1239`; V4 history "precision study"
- Engram tables stay on the host: FP8 `[rows,256]` + E8M0 `[rows,8]`, mmapped (~100 GB), rows gathered per step by a C++/OpenMP pass with an E4M3 LUT straight into pinned staging buffers (1.00 -> 0.60 ms/round). — `V41/README.md:143-145`; `V41/ops/decode/engram_gather.cpp`; `V41/GIT_HISTORY.md:2417-2436`
- Loading: `CheckpointWeights` reads `model.safetensors.index.json` (its SHA256 is the cache identity), builds rank-local units through `WeightCache(root).get_or_build(key, builder)` stored under `/dev/shm/ljqinfer_dsv41f`, with file locking and atomic publication; a hit "maps CPU tensors without calling the builder"; H2D still required. Reported: weight load 5.59 s hot / 18.8 s cold; shm cache rebuild for 8 ranks ~60 s, 282 GB. — `V41/model/checkpoint_weights.py:1-40`; `V41/model/wcache.py:1-25`; `V41/GIT_HISTORY.md:756, 772`
- V4: `python -m model.wcache plan|build|build-final|verify|hold|status` builds a tmpfs cache at `/dev/shm/ljq_dsv4f_tp8` that "preserves checkpoint bytes exactly"; routed experts are packed into contiguous per-layer banks; oracle load went 95 s -> 16 s with a final-tree snapshot. — `V4/model/wcache.py:1-16`; `V4/model/weights.py:1-14`; `V4/model/config.py:11-12`; V4 history "oracle fast load"

### Inferences
- Host RAM requirement is large and undocumented as a requirement: 282 GB shm weight cache + ~100 GB Engram mmap + 80 GB pinned cold-KV arena for V4.1 implies a host with several hundred GB of RAM. (Sum of logged figures; not stated as a requirement.)
- GPU memory in steady state for V4.1 is ~70 GB of 80 GB per card (69.4 GB after pool sizing; 71.9 GiB after wider prefill workspace), leaving little headroom.

### Gaps
- No accuracy evaluation of the quantized engines against a full-precision or official reference on any benchmark; see section 9.
- Checkpoint download source/revision is not given (only local paths and a tech-report SHA256 in `V41/IMAGE_SUPPORT.md`).

---

## 7. Serving layer and feature coverage

### Takeaway
A three-tier serving stack: FastAPI HTTP front end (port 8000) exposing both OpenAI Chat Completions and Anthropic Messages -> localhost engine RPC (port 62001) -> TP8 worker with a small custom scheduler. Supported: streaming (SSE) and blocking, tool calls (parsed from the model's DSML format), reasoning content / reasoning effort, temperature, cancellation, prefix-cache usage reporting, and (V4.1) base64 image input. Not supported: custom stop sequences, `n > 1`, structured output / JSON mode, forced `tool_choice`, logprobs, per-request top_p/top_k; batching is capped at 4 concurrent rows.

### Cited Findings
- Endpoints (V4.1): `GET /health`, `POST /v1/messages/count_tokens`, `GET /v1/models`, `POST /v1/messages` (Anthropic), `POST /v1/chat/completions` (OpenAI); engine RPC: `/health`, `/generate`, `/stop/{id}`, `/cancel/{id}`. V4 has the same minus `count_tokens`. — `V41/server/server.py:101-296`; `V41/server/engine_server.py:28-94`; `V4/server/server.py`; `V4/server/engine_server.py`
- Auth is a hard-coded development key: `API_KEY = "devkey"`; README: "Replace development key `devkey` before exposing the service." — `V41/server/server.py:31`; `V41/README.md:171-172`
- Explicit rejections in the OpenAI adapter: `n != 1`; `response_format` other than `{"type": "text"}` ("only response_format.type='text' is supported"); any `stop` ("custom stop sequences are not supported"); `tool_choice` other than `auto`/`none`. Responses always carry `"logprobs": None`. — `V41/server/openai_protocol.py:56-65, 201, 232`; same in `V4/server/openai_protocol.py:56-63`
- "tests: drop the stop_sequences case -- the engine never promised it ... 27/27 now." — `V41/GIT_HISTORY.md:3969-3975`
- Tool calls and reasoning: OpenAI `tools`, assistant `tool_calls`, `tool` role messages and `reasoning_content` are mapped to/from Anthropic-style `tool_use`/`tool_result`/`thinking` blocks; streaming emits `tool_calls` deltas and `reasoning_content` deltas; `finish_reason` = `tool_calls`/`stop`/length. The model-specific encoder (`server/encoding_dsv41.py`, 933 lines) is vendored from the official encoder revision `2bc89ac5...`. — `V41/server/openai_protocol.py:36-48, 94-117, 163-194, 255-289`; `V41/README.md:163-166`
- Reasoning effort maps to the DSV4 template's three levels (low/high/max, default low). — V4 history "service: reasoning effort maps to DSV4 template 3 levels"
- Usage includes `prompt_tokens_details.cached_tokens`; streaming clients can read engine stats. — `V41/server/openai_protocol.py:144-157`; `V41/GIT_HISTORY.md:3823`
- Sampling controls actually honoured: per-request temperature (carried in the rank header in milli-units; rows in one batch can mix temperatures); top-p fixed at 0.95. — `V41/GIT_HISTORY.md:4293-4305`; `V41/ops/decode/sampling.py:29-32`
- Model name `ljqinfer-dsv41f`; default and max output tokens 16,384. — `V41/server/service.py:30,36`; `V41/server/server.py:32`
- Scheduler: FIFO queue; batch boarding with 0.10 s grace and a door that reopens every 128 rounds; rows leave independently; over-long prompts and bad images are rejected per request without stopping the batch. Metrics: `wall_ms_per_step`, `model_step_host_ms`, `prefill_stall_seconds`, `decode_tps`, `cache_hit_tokens`, cache load/store seconds. — `V41/strategy/decode_worker.py:663-745`; `V41/GIT_HISTORY.md:3802-3820, 4268-4287`
- Admission validation: token ids are checked (`0 <= id < vocab_size`) before touching a kernel, after an out-of-range id "tripped a device-side assert ... poisoning the CUDA context of all eight ranks". — V4 history "Engine robustness: gloo control plane + admission validation"
- Image input (V4.1 only): OpenAI `image_url` with base64 data URLs; static PNG/JPEG/WEBP/BMP; no remote URLs/video; max 8 images, 16 MiB/image, 32 MiB/request, 40 MP/image, 8,192 vision tokens total; symmetric TP8 native vision tower; "Image-containing requests bypass cold KV caching"; 600-second watchdog on image OPEN. — `V41/IMAGE_SUPPORT.md`
- Live validation noted: "OpenAI and Anthropic tool calls in blocking and streaming modes", explicit cancellation followed by healthy requests. `tests/api_suite.py` 27/27 is cited as the regression gate on later commits. — `V41/GIT_HISTORY.md:1904-1906, 4046`

### Inferences
- "Continuous batching" in the vLLM sense (admit any request on any step) is deliberately not implemented: joining mid-flight is limited to once per 128 rounds (~2 s at 16 ms/round) because prefill is serialized on the same GPUs and stalls active rows. Concurrency above 4 queues.
- This is a single-tenant appliance design: one model, one machine, one fixed configuration ("A specialised engine has exactly one configuration", `V41/GIT_HISTORY.md:3719-3724`), a dev API key, no TLS, no rate limiting, no multi-model routing.

### Gaps
- No load-test data for V4.1/A100 beyond 4 concurrent requests and "41 production requests". No TTFT/latency percentiles.
- No evidence of JSON-schema/grammar-constrained decoding anywhere in either instance.
- Pre-admission cancellation, NCCL device-hang recovery, whole-service peak VRAM are explicitly "not verified / not claimed" (`V41/IMAGE_SUPPORT.md`).

---

## 8. What GIT_HISTORY.md reveals about how the agent built and optimized the engines

### Takeaway
The logs read as a disciplined, measurement-driven lab notebook: build a slow correct oracle first, gate every change on bit-exactness or teacher-forced token match, attack whatever a profiler/ablation ledger says is largest, record the before/after number in the commit message, and write down failed experiments ("do not retry") with the reason. Cumulative V4.1 decode: 239 ms eager -> 82.3 ms first graph replay -> ~16 ms/step; V4 decode: 17 s/step oracle -> 297 ms -> 25.8 ms/step.

### Cited Findings
**V4 (DeepSeek-V4-Flash-0731) sequence — all from `V4/GIT_HISTORY.md`, cited by commit subject**
- Oracle first: "oracle prefill milestone: full-model forward semantically correct"; teacher-forced gate "56/64"; multi-process NCCL TP8 decode "12/12 gold match, 17s/step vs 129s".
- Fused FP4 MoE prefill kernel: TF gate 233 s -> 20 s, decode 17 s/step -> 0.5 s/step.
- First CUDA graph of the B1Q8 verify step: "graph 60.7ms vs eager 251.6ms"; through `model_api`: "297->65 ms/step".
- Per-knife decode log (B1Q8 ms/step): 59.3 -> 47.7 (derived projection rings: project once per token instead of Qx128 rows) -> 44.25 (fused Hadamard FP4 qdq) -> 40.12 (per-step position context cache) -> 39.95 (replicated embedding) -> 39.4 (BF16 head GEMM) -> 37.5 (in-place fp8 qdq) -> 36.9 (rms scale) -> 36.3 (fused silu-mul-clamp) -> 35.4 (fp32 skinny GEMM) -> 32.1 (sparse_attn split-K S=8 + unrolled compressor tail) -> 30.1 (compressor reads rings via rowmap).
- Long-context: indexer fused gather+score+reduce early-exit kernel 49.4 -> 42.2, live-prefix top-k 42.2 -> 35.8; `keff` truncation + interleaved split-K made sparse attention tier-independent (1.07–1.08 ms at 8K/512K/1M; step at 1M 30.54 -> 29.43).
- Host path: 4xi64 header instead of pickled commands 32.5 -> 31.08 ms; analysis "graph replay launch 18.38 ms + result sync 11.79 ms ... strategy layer adds only 0.17 ms ... `.item()/.tolist()` cost 0.10 ms/step total, so the planned D2H removal was measured and dropped as a no-op".
- Batch scaling series A1–A10 (B4 83.25 -> 46.64 ms; NCCL kernels at B4 323 -> 143); FP4 PRMT sign-merge ("exhaustive 2^32 GPU test old vs new, mismatch=0") B4 46.76 -> 45.01, B1 26.0 -> 25.8 — the README's V4 numbers.
- Final milestone for single stream on service: "B1Q8+MTP at 31.08 ms/step (was 49.4 ms when this line of work started)", `decode_tokens_per_step 2.154`.

**V4.1 sequence — `V41/GIT_HISTORY.md` line numbers**
- State/caching/serving scaffolding with CPU tests first (commits 1–13, `:6-289`), then prefill kernels (`:295-930`, see section 5), then decode.
- Decode trajectory, B1Q6 graph-replay ms (verify forward only until `:1701`): 239.2 eager / 82.3 first replay (`:1046`) -> 63.6 -> 47.17 fused FP8 GEMV for M<=8 (`:1052-1067`) -> 41.61 FP4 decode GEMV (`:1073-1092`) -> 40.72 V4 rope/rms leaves (`:1124`) -> 40.49 radix top-K (`:1139`) -> 37.87 paged sparse attention kernel ported from V4 (`:1159`) -> 28.98 V4's fused FP4 MoE decode kernel (`:1169`) -> 26.67 load-time FP8->BF16 + cuBLAS (`:1212`) -> 24.69 fused quant round-trip (`:1227`) -> 24.25 fused rope (`:1254`) -> 22.77 batched BF16 grouped GEMM (`:1276`) -> 22.63 (`:1295`) -> 21.98 NCCL Tree (`:1359`) -> 21.17 cached weight casts (`:1378`) -> 20.65 fused swiglu (`:1398`) -> 20.60 (`:1412`) -> 19.41 fused mHC gate GEMV (`:1523`) -> 19.17 fused router (`:1537`) -> 18.58 router split-K (`:1552`) -> 18.48 (`:1564`) -> 16.96 fused attention row-id construction, ~500 launches/step removed (`:1580`) -> 16.53 (`:1595`) -> 15.94 index history gathered once per step (`:1611`) -> 15.86 -> 15.84 (`:1625-1636`).
- Full speculative round (verify + draft + commit), ms/round: 37.66 graph vs 103.57 eager (`:1713-1715`) -> 31.33 drafter as second graph (`:1730`) -> 28.03 (`:1744`) -> 25.93 in-graph ring publish (`:1764`) -> 23.36 fused FP4 path for drafter MoE, draft 6.9 -> 3.64 ms (`:1778-1781`) -> 22.43 drafter tables gathered at build, all-reduces per draft 12 -> 6 (`:1800-1806`) -> 21.2 single D2H + overlap (`:1848-1850`) -> 20.88 numpy Engram hash (`:1873`).
- Service-level ms/step on short / 32K prompts after integrating serving: ~431 -> ~36 ms/round by fusing live-prefix index scoring (`:1920-1922`); 35.7 -> 27.8 (`:1932`); 30.38 -> 25.30 host tax (`:2010`); ... 20.57/23.54 -> 20.43/23.07 router on tensor cores (`:2226`); 19.44/22.43 -> 18.91/21.87 shared expert on a side stream inside the graph (`:2260-2270`); 17.70/21.05 -> 17.45/20.80 fused draft sampling (`:2313`); 32K 20.70 -> 18.18 live index scan as one MMA (19.3 us vs 339.3 us per call) (`:2342-2354`); 16.61 -> 15.87 / 17.01 -> 16.26 mHC gates on their own stream (`:2448-2465`); down to 15.44 / 15.88 `model_step_host_ms` (`:2553-2554`).
- Draft-acceptance work: seeding the drafter ring with the prompt tail and every accepted row raised accept 1.41 -> 2.4 tok/round (`:1984`); batch verify-window off-by-one fix took b=4 from "speculation dead" [(1,220)] to working (`:3475-3512`); batch-invariant packed-FP8 GEMM raised b=1 MTP acceptance 0.99 -> 1.45 (`:4029-4046`).

**Methodology visible in the logs**
- Amdahl/ablation ledger: monkeypatch real engine functions to no-ops, recapture the graph, measure the drop: attention 18.1%, MoE 17.4%, projection 13.7%, all-reduce 11.8% of 20.596 ms; "even zeroing all four gives only ~1.9x -> 10.86 ms"; cross-checked against CUPTI (AR 11.8% vs 13.4%; MoE 3.585 vs 3.56 ms). — `V41/dsv41_review/amdahl_engine.md:1-28`
- 100%-coverage kernel ledger at 32K: 17.044 ms/step = 110 kernel types, 1,943 launches; 56.7% "real work" (MoE 3.86, dense GEMM 3.62, attention 1.46, hc_gemv 0.66), 17.1% communication (one-shot AR 2.417 ms/89 calls + AllGather 0.491), 26.2% "tax" spread over ~86 small kernels. — `V41/dsv41_review/decode_findings.md:129-158`
- Per-layer trace: 31 baseline layers at 288–303 us each; step tail (layer 39 + sampling/draft/host sync) 5.1 ms = 27.4% including an 872 us pure GPU-idle gap. — `V41/dsv41_review/layer40_profile.md:10-35`
- Bandwidth accounting against hardware ceilings: cuBLAS BF16 at M=6 reaches 1.45 TB/s "(A100 peak ~1.55)"; MoE gate/up kernel 83% of bandwidth. — `V41/dsv41_review/decode_findings.md:49-54, 76-78`
- A/B discipline: interleaved same-machine runs, medians of 3–4 runs with "disjoint ranges", accepted-token/step counts used as a correctness guard ("any change that moves the step count changed the output"). — `V41/GIT_HISTORY.md:2410-2411`; `V41/dsv41_review/decode_glue_findings.md:3-6`
- Self-correction: the "rank 0 all-reduce skew = 9 ms/step" finding was retracted after aligning 8 per-rank traces on absolute timestamps (it was a cumulative total dominated by the first collective after profiler start). — `V41/dsv41_review/rank_skew_finding.md:1-22`; `V41/GIT_HISTORY.md:2209-2211`
- Insight recorded: inside a CUDA graph "meta ops (view/t/slice/empty) are zero cost"; removing 80 launches bought only 0.14 ms (~1.75 us/launch), so "rank by self time", not launch count. — `V41/dsv41_review/decode_findings.md:27`; `V41/GIT_HISTORY.md:1139-1141, 1298-1302`
- Operational rules the agent wrote for itself: never `pkill -f`, no `sleep`-waiting, write `.sh` files for `setsid`, anchor edits by line number + assert, new master port per run. — `V41/dsv41_review/decode_findings.md:35-40`
- Hygiene commits: "no switches left" (all env toggles removed), dead-code removal (V4: 890 lines, pybind exports 52 -> 37), deletion of `.bak` files, "decode worker: one deployment, no knobs" (1,076 -> 602 lines). — `V41/GIT_HISTORY.md:3719-3757`; V4 history "ops: remove 890 lines of superseded dead code"

**Dead ends recorded (with measured verdicts)**
- FP8-direct dense GEMV/GEMM on CUDA cores: 23.0 ms vs 20.6 ms baseline ("M=6 is too skinny; time goes to ALU byte unpack"); v10 rewrite 3–4x faster than v9 but only +4% vs cuBLAS -> not wired; tensor-core variant with in-register unpack 0.57x of cuBLAS. — `V41/dsv41_review/decode_speed.md:20-29`; `V41/dsv41_review/decode_findings.md:61-114`. (Later superseded by the `mma.m16n8k16` packed-FP8 kernel at `V41/GIT_HISTORY.md:4029` — an example of principle "one failure must not become a permanent taboo".)
- NCCL env tuning beyond Tree (`NCCL_PROTO=LL`, channel counts): 0.63 ms slower. MoE down-kernel `kRows 4->8`: faster but `maxdiff nan` -> "fake gain, rolled back". — `V41/dsv41_review/decode_findings.md:42-47`
- Fusing `wq_a`+`wkv` into one taller GEMM: slower at first (10.10 -> 10.68 s) (`decode_kernel_ledger.md:54-58`), later landed in a different form with copy-free consumers (`V41/GIT_HISTORY.md:2276`).
- Decode-private single-pass thin GEMM without split-K: 21.02/24.49 vs 20.57/23.56 baseline; "Split-K is not waste here". `FastAllReduce.BLOCKS` 32/48 worse than 16. — `V41/dsv41_review/rank_skew_finding.md:59-72`
- `_hc_gates_collapse` blocked two-pass rewrite: 12–17% slower, rolled back. — `V41/dsv41_review/decode_findings.md:169-196`
- V4: hand-written M==8 GEMM slower than cuBLAS (31.2 -> 20.9 us when dropped); MT=32 skinny variant 1.5x slower; cp.async double-buffer attention prefetch +13% slower; `__launch_bounds__` regs cap +6% slower; "cap indexer scan rows per tier" landed (49.4 -> 35.3 ms) then reverted in favour of a single-graph fused kernel; qdq-GEMM fusion lost all 16 screened cases ("Withdraw prior 2ms forecast"). — V4 history, respective commits

### Inferences
- The logs support the README claim that later instances inherit from earlier ones: V4.1's biggest single decode wins (37.87 -> 28.98 MoE kernel, 40.49 -> 37.87 attention kernel) are direct ports of V4 kernels, and the control-plane design (Gloo group, opcode header) is explicitly "aligned with V4".
- Commit prose style changes over time (terse engineering notes -> narrative English -> Chinese notes), suggesting multiple sessions/agents/prompts; there are no author fields or timestamps in the exported history, so human-vs-agent authorship of individual commits cannot be determined from the repo.

### Gaps
- GIT_HISTORY.md contains only commit messages (no hashes for most entries, no dates, no diffs), so individual claims cannot be tied to code revisions; bench scripts referenced under `/tmp` or `bench/` (V4.1) were deleted or never committed.
- Total wall-clock time, token cost or number of agent sessions used to produce either engine is not recorded.

---

## 9. Limits, trade-offs and how correctness is validated

### Takeaway
The engines trade generality for speed in every dimension: one model, one checkpoint layout, exactly 8 A100s on NVLink, batch <= 4, fixed speculative window, fixed top-p. Correctness is established by self-consistency (bit-exact kernel-vs-reference leaf tests, eager-vs-graph equality, B1-vs-batched equality, teacher-forced token match against an in-house oracle, needle-in-haystack and API suites), not by an independent full-model accuracy evaluation; the docs are candid that several numerical parity gates fail or remain unvalidated.

### Cited Findings
- Fixed topology/model: constants `WORLD = 8`, `MAX_BATCH = 4`, `WINDOW = 6`, hard-coded weight path; "A specialised engine has no knobs: every number below is a fact about the model and the machine it was built for". — `V41/model/weights.py:11`; `V41/strategy/decode_worker.py:55-69`
- Launch environment is fragile by the authors' own account (V4): "A wrong environment can leave /health normal while the first real request triggers an illegal memory access during MONO CUDA Graph capture and poisons the whole CUDA context ... do not 'optimize', wrap or rewrite [this launch]". — `V4/start_tp8_service.sh` (Chinese header comment)
- Batch-dependence of outputs: because reduction order depends on GEMM shape, "3/4 replies byte-identical to the serial run, the 4th diverges deterministically (batch width reorders the reduction)"; "at the first divergence the top-2 logits are 18.000 vs 17.875 -- exactly one bf16 ULP apart". Batch-internal determinism is exact. — `V41/GIT_HISTORY.md:3506-3510, 3614-3616`
- Non-determinism found and fixed in prefill MoE (`scatter_add` atomics): "prefill repeated 24 times: 4 distinct results before, 1 after". — `V41/GIT_HISTORY.md:4054-4075`
- Cache hits are approximate by design: SWA bounded replay of the last 128 tokens "deliberately accepts approximate states ... cold/warm generation need not match token for token", justified by the vendor tech report section 3.2.2. Replay drift 0.18 relative L2 on logits with top-1 agreeing was accepted. — `V41/IMAGE_SUPPORT.md` ("Cache correctness criterion"); `V41/GIT_HISTORY.md:710-713`
- Chunked prefill is not bit-identical to single-pass (cuBLAS picks a different tile/split-K per M); gate became task-level: "every split must keep top-1 and a KL under 1e-3" (measured KL <= 3.5e-6). — `V41/GIT_HISTORY.md:850-873`
- Acknowledged unvalidated items (V4.1): "Free-propagation reference parity still has an ordinary failing test"; "Trained-checkpoint accuracy, full-model long-context performance and DSpark generation remain unvalidated" (early README); "Independent whole-model CED/spec logits and acceptance parity ... Baseline also exhibits batch/solo output differences" (later IMAGE_SUPPORT); CPU regression "215 passed / 16 pre-existing failures / 78 skipped". — `V41/README.md:87-93`; `V41/IMAGE_SUPPORT.md`
- V4 gates: teacher-forced "MATCH 58/64 (>=55), first_diverge=45 == baseline" vs its own BF16 oracle, with a "semantic" criterion (divergences must be near-ties); greedy decode reproduces a 44-token DSML tool call; needle tests at 64K (24/24); batch matrix 11/11 token-identical to B=1 after removing the M<=8 GEMM fork; HTTP regression for 128-token boundary lengths. — V4 history "MoE fused prefill", "test: post-fix correctness regression - ALL GATES PASS", "fix(batch-invariance)"
- Serious bugs that slipped past gates and were found later: V4 sparse-attention early-exit dropped valid keys ("First token stayed correct, tokens 2+ degenerated into garbage ... needle tests only stress the first step"); V4 `compressor_tail` read an fp32 norm weight as bf16; V4.1 TP conversion ran only 1/8 of the MoE on ranks 1–7; V4.1 batch verify off-by-one disabled speculation at b>1. — V4 history "fix(decode): remove sparse_attn_paged pacc early-exit", "fix(compressor_tail)"; `V41/GIT_HISTORY.md:789-790, 3475-3482`
- Speculative decoding trade-off: the README headline 191 tok/s depends on acceptance (2.065 extra tokens/step); with poor acceptance single-stream throughput falls toward 1000/16 ≈ 62 tok/s (e.g. probe shows 59.4 tok/s at b=1 with tok_per_step = 1 on a synthetic stream). — `ROOT/README.md:76-78`; `V41/GIT_HISTORY.md:3145-3152`
- Prefill blocks decode: a boarding request's prefill stalls every active row; mitigated only by batching arrivals. — `V41/GIT_HISTORY.md:3802-3812`
- Memory headroom: ~70–72 GiB of 80 used per GPU at 4M-token pool / 12K chunk. — `V41/GIT_HISTORY.md:3794, 4190`

### Inferences
- There is no quality benchmark (e.g. task accuracy vs the official API or a reference implementation at scale) in the repo; equivalence is argued kernel-by-kernel plus short greedy-text comparisons. For a quantized, approximate-replay, sampling-verified speculative engine this is the main unquantified risk for adopters.
- Portability cost is high: moving to another GPU count, GPU generation (e.g. Hopper with native FP8) or model would invalidate hard-coded shapes and many measured "optimum" constants (e.g. `BLOCKS = 16`, split-K factors); the project's answer is to re-run the agent, not to parameterize.

### Gaps
- No fault-tolerance story (a failed rank tears down the torchrun group); no hot restart of a single GPU.
- No comparison in this repo against vLLM/SGLang/TensorRT-LLM on the same hardware; the README only says A100 and 910B3 are "valuable deployment targets with limited mature off-the-shelf options".

---

## 10. How the V4-Flash and V4.1-Flash implementations differ

### Takeaway
V4 (older, self-contained) is a mostly monolithic design — one 1,328-line `arch.py`, one 2,618-line CUDA file, raw CUDA kernels only, NCCL for the main all-reduce, Q=8 window, per-slot-tuple graphs, 384K default context. V4.1 (newer) is a ground-up rewrite with strict server/strategy/model/ops layering and separate prefill vs decode operator sets, adds Triton kernels, the one-shot NVLink all-reduce, width-keyed graphs, a rank-0 prefix cache broadcast over NVLink, Engram host tables, an encoder/decoder (CED) prefill split and image input — and ends up ~1.5x faster on every headline metric — but it physically depends on V4's kernel sources.

### Cited Findings
| Aspect | V4-Flash-0731 (`V4`) | V4.1-Flash (`V41`) | Source |
|---|---|---|---|
| Model | 43 layers, dim 4096, 256 experts, compress ratios alternating 4/128 on every layer, indexer 64 heads | 40 layers, dim 5120, 384 experts, 4 shared KV source layers (ratios 2,2,2,1), Engram n-gram tables, mHC x4, vision tower | `V4/model/args_dsv4.py`; `V41/model/v41_config.json` |
| Spec window | Q=8 (`SPEC_Q = 8`) | Q=6 (`WINDOW = 6`) | `V4/model/model_api.py:99`; `V41/strategy/decode_worker.py:63` |
| Code layout | `model/arch.py` + `ops/dsv4_wgemm.cu` monoliths; `bench/` holds 56 probe/gate scripts | `model/{prefill,decode,dspark,past,paging,...}`, `ops/prefill/*` and `ops/decode/*`; pytest suite (5.2k lines) | file listing |
| Kernel tech | CUDA C++ only (8 `.cu`, 4,671 lines) + cuBLAS + CUTLASS | CUDA C++ (23 `.cu`) + 15 Triton modules + cuBLAS + CUTLASS + 7 V4 `.cu` files loaded out-of-tree | section 2 |
| Main all-reduce | NCCL (peer AR for hidden vector disabled; peer AR only for indexer score rows) | Custom one-shot IPC all-reduce for all BF16 tensors <= 1 MB; NCCL Tree otherwise | section 3 |
| MoE sharding | TP over expert width (256/rank) | started EP8 (48 experts/rank), converted to TP (288/rank, all 384 experts per rank) | `V4/model/config.py:60`; `V41/GIT_HISTORY.md:738-776` |
| Graph keying | per slot / per `tuple(slots)`; per-capacity-tier idea reverted | one verify + one draft graph per batch width, slots via refillable row map, all widths captured at startup | V4 history "batch step plumbing"; `V41/GIT_HISTORY.md:3310-3330, 3598-3616` |
| Context default | 384K captured (`max_seq_len=393216`), API limit aligned to 1M engine capacity earlier | `MAX_SEQ = 1<<20`, per-row cap = pool/4 = 1M | `V4/model/args_dsv4.py`; `V41/strategy/decode_worker.py:67-69` |
| Prefill | all 43 layers per token; 12K chunks (`DEFAULT_PREFILL_CHUNK_TOKENS = 12*1024`); 8,018 tok/s @12K | 20 encoder layers per token + 128-token decoder finish; 12,288 chunks; ~12,500 tok/s | `V4/model/model_api.py:28`; section 5 |
| Prefix cache | "Cold KV Format V2": 128-token blocks, per-rank pinned slabs, 80 GB default (`LJQINFER_COLD_KV_GB`), hit = (floor(n/128)-1)*128 with tail block recomputed; restore 32K hit 3.56 s -> 0.12 s | token-exact trie, any prefix length, only global KV stored, 128-token bounded replay, single host cache on rank 0 broadcast over NVLink | V4 history "Cold KV Format V2", "cold kv v2: allocate contiguous row spans"; `V41/README.md:46-61`; `V41/GIT_HISTORY.md:4206-4215` |
| Sampling | T default 1.0, top-p 0.95 inside top-1024 window, Gumbel from rank 0 | per-request temperature, full-vocabulary sort nucleus p=0.95, shared device RNG seed | section 4 |
| API | OpenAI + Anthropic, tools, streaming | same + `count_tokens` + base64 image input | section 7 |
| Launch | `start_tp8_service.sh` (engine_server under torchrun + server) | `torchrun ... -m strategy.decode_worker` + `python -m server.server` | `V4/start_tp8_service.sh`; `V41/README.md:168-169` |
| Docs | no README; GIT_HISTORY only | README (stale), IMPORT.md, IMAGE_SUPPORT.md, `dsv41_review/` findings | file listing |
| Headline | 8,018 tok/s prefill; B1 25.80 / B4 45.01 ms; 125 tok/s | 12,500; 16.14 / 29.93 ms; 191 tok/s | `ROOT/README.md:26,30` |

- V4.1 began as a clean-room repo: "Fresh repository for DeepSeek-V4.1-Flash on node09. No inherited V4 Git history, model runtime, weights, or generated binaries. HTTP code is migrated from the original server directory." — `V41/README.md:3`
- V4.1 initially built decode out of prefill operators ("V4 repo decode path prefill imports = 0; V4.1 = 13") and then replaced them one by one with decode-specific kernels, several ported from V4 ("The MoE math is identical between V4 and V4.1, so this is V4's kernel rather than a third rewrite"). — `V41/dsv41_review/amdahl_engine.md:30-39`; `V41/GIT_HISTORY.md:1180-1185`
- B4/B1 step ratio: V4 45.01/25.80 = 1.74x; V4.1 29.93/16.14 = 1.85x (my arithmetic from `ROOT/README.md:26,30`).

### Inferences
- The V4.1 engine's speed advantage has three separable sources that the repo does not disentangle: a smaller verify window (6 vs 8 rows) and fewer layers (40 vs 43); architectural changes in the model (shared KV sources instead of per-layer compressors/indexers); and engine improvements (one-shot AR, side streams inside the graph, Triton fusions, width-keyed graphs). A like-for-like engine comparison is therefore not possible from these logs.
- V4 looks frozen at the state used for its README numbers; several V4.1 ideas (one-shot AR for hidden vectors, packed-FP8 MMA GEMM, side-stream overlap) were not back-ported as far as the V4 log shows.

### Gaps
- No document in the repo compares the two engines directly or explains which V4.1 gains are attributable to model changes vs engine changes.
- The V4 instance's default `PEER_AR_ROWS` switch still reads an environment variable (`V4/ops/peer_ar_rows.py:19`), which contradicts the V4 commit "ops: remove all implicit env-var switches from the decode path"; it was added later and I did not find a follow-up cleaning it.
