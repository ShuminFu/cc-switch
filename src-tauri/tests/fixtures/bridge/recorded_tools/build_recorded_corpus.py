"""candidates.jsonl -> recorded_corpus.jsonl (inputs only).

Usage: python3 build_recorded_corpus.py candidates.jsonl recorded_corpus.jsonl

Afterwards sanitize the inputs and record `expected` (see ../README.md): the
committed `expected` values come from the pre-IR tree (3d88e770^).
"""
import json, sys
from collections import Counter

cands_path, out_path = sys.argv[1], sys.argv[2]
cands = [json.loads(l) for l in open(cands_path, encoding="utf-8")]

# The one real provider payload found in the repository itself.
cands.append({
    "ptype": "gemini_resp",
    "source": "repo:src-tauri/src/proxy/usage/parser.rs#test_gemini_response_with_thoughts "
              "(added in 5376ea04, PR #508; marked there as a user-reported real response)",
    "title": "Gemini response with thoughtsTokenCount",
    "payload": {
        "candidates": [{
            "content": {"parts": [{"text": "", "thoughtSignature": "EvcECvQE..."}], "role": "model"},
            "finishReason": "STOP",
        }],
        "modelVersion": "gemini-3-pro-high",
        "responseId": "yupTafqLDu-PjMcPhrOx4QQ",
        "usageMetadata": {
            "candidatesTokenCount": 50,
            "promptTokenCount": 8383,
            "thoughtsTokenCount": 114,
            "totalTokenCount": 8547,
        },
    },
})

KINDS = {
    "anth_req": ["a2o", "a2g", "a2resp"],
    "anth_resp": ["a2r"],
    "anth_sse": ["a2r_stream"],
    "chat_resp": ["o2a", "c2r"],
    "chat_sse": ["o2a_stream", "c2r_stream"],
    "resp_req": ["resp2c", "resp2a"],
    "resp_resp": ["r2a"],
    "resp_sse": ["r2a_stream"],
    "gemini_resp": ["g2a"],
}


def input_for(kind, p):
    if kind == "a2resp":
        return {"body": p, "cache_key": None, "codex_oauth": False, "fast_mode": False}
    if kind in ("c2r_stream", "a2r_stream"):
        return {"request": {}, "sse": p}
    if kind == "resp2c":
        return {"body": p, "reasoning": None}
    if kind == "resp2a":
        return {"body": p, "default_max_tokens": 8192}
    return p


def source_of(c):
    s = c["source"]
    return s if s.startswith("repo:") else "vendor-docs:" + s


lines = []
per_kind = Counter()
for n, c in enumerate(cands):
    for kind in KINDS[c["ptype"]]:
        per_kind[kind] += 1
        lines.append({
            "id": f"rec-{n:03d}-{kind}",
            "kind": kind,
            "payload": f"p{n:03d}",
            "source": source_of(c),
            "title": c["title"],
            "input": input_for(kind, c["payload"]),
        })
with open(out_path, "w", encoding="utf-8") as f:
    for l in lines:
        f.write(json.dumps(l, ensure_ascii=False) + "\n")
print(len(cands), "payloads,", len(lines), "cases", dict(per_kind))
