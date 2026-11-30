"""Harvest verbatim example payloads from vendor docs into candidates.jsonl.

Usage: python3 harvest_vendor_docs.py <fetch_vendor_docs out_dir> candidates.jsonl

Only payloads that parse as-is (no edits) are kept: JSON code blocks, cURL
request bodies, complete SSE streams (message_start .. message_stop) and the
JSON printed by executed notebook cells. Fragments and examples with `...`
placeholders do not parse and are dropped. Each candidate is
{"ptype", "payload", "source", "title"}; duplicates (same payload) are dropped.
"""
import json, re, sys, os, glob
import yaml

root = sys.argv[1]
out = sys.argv[2]
cands = []

FENCE = re.compile(r"^(\s*)```([A-Za-z]*)([^\n]*)\n(.*?)^\1```\s*$", re.S | re.M)


def canonical_url(text, fallback):
    m = re.search(r"^url:\s*(\S+)", text, re.M)
    return m.group(1) if m else fallback


def classify_json(v):
    if not isinstance(v, dict):
        return None
    if v.get("type") == "message" and isinstance(v.get("content"), list) and v.get("role") == "assistant":
        return "anth_resp"
    if isinstance(v.get("messages"), list) and "model" in v and "max_tokens" in v:
        # OpenAI-compat examples would carry image_url / developer roles
        s = json.dumps(v)
        if '"image_url"' in s or '"role": "developer"' in s:
            return None
        return "anth_req"
    return None


def curl_bodies(block):
    # -d '...' / --data '...' / --data-raw '...' with a single-quoted JSON body
    for m in re.finditer(r"(?:-d|--data|--data-raw)\s+'(.*?)'(?=\s*(?:\\\n|$|\|))", block, re.S):
        yield m.group(1)
    # heredoc: -d @- <<'EOF' ... EOF  /  <<EOF
    for m in re.finditer(r"<<\s*'?(\w+)'?\s*\n(.*?)\n\1\b", block, re.S):
        yield m.group(2)


def add(ptype, payload, source, title):
    cands.append({"ptype": ptype, "payload": payload, "source": source, "title": title})


for path in sorted(glob.glob(os.path.join(root, "anth", "*.md"))) + [
    os.path.join(root, "docs.claude.com_en_api_messages-examples.md"),
    os.path.join(root, "docs.claude.com_en_api_messages.md"),
]:
    text = open(path, encoding="utf-8").read()
    url = canonical_url(text, "https://docs.claude.com/" + os.path.basename(path))
    for m in FENCE.finditer(text):
        indent, lang, title, body = m.group(1), m.group(2), m.group(3).strip(), m.group(4)
        # strip the fence indentation
        if indent:
            body = "\n".join(l[len(indent):] if l.startswith(indent) else l for l in body.split("\n"))
        if lang == "sse" or (lang in ("text", "") and "event: message_start" in body):
            if "event: message_start" in body and "event: message_stop" in body:
                add("anth_sse", body, url, title)
            continue
        if lang == "json":
            try:
                v = json.loads(body)
            except Exception:
                continue
            t = classify_json(v)
            if t:
                add(t, v, url, title)
            continue
        if lang == "bash" and "curl" in body and "/v1/messages" in body and "count_tokens" not in body and "batches" not in body:
            for raw in curl_bodies(body):
                try:
                    v = json.loads(raw)
                except Exception:
                    continue
                t = classify_json(v)
                if t == "anth_req":
                    add(t, v, url, title or "cURL")

# OpenAI: x-oaiMeta examples of createChatCompletion / createResponse
spec = yaml.safe_load(open(os.path.join(root, "openai_openapi.yaml"), encoding="utf-8"))
SPEC_SRC = "https://github.com/openai/openai-openapi/blob/master/openapi.yaml"
for p, ops in spec["paths"].items():
    for method, op in ops.items():
        if not isinstance(op, dict):
            continue
        oid = op.get("operationId")
        if oid not in ("createChatCompletion", "createResponse", "getResponse"):
            continue
        exs = op.get("x-oaiMeta", {}).get("examples")
        exs = exs if isinstance(exs, list) else [exs] if exs else []
        for ex in exs:
            title = f"{oid}: {ex.get('title', '')}"
            src = f"{SPEC_SRC}#{oid}/{ex.get('title', '')}"
            req = ex.get("request")
            curl = req.get("curl") if isinstance(req, dict) else req
            resp = ex.get("response", "")
            if oid == "createResponse" and curl:
                for raw in curl_bodies(curl):
                    try:
                        add("resp_req", json.loads(raw), src, title + " (request)")
                    except Exception:
                        pass
            r = resp.strip()
            if r.startswith("{"):
                try:
                    v = json.loads(r)
                except Exception:
                    continue
                if v.get("object") == "chat.completion":
                    add("chat_resp", v, src, title + " (response)")
                elif v.get("object") == "response":
                    add("resp_resp", v, src, title + " (response)")
            elif "data:" in r:
                sse = resp if resp.endswith("\n") else resp + "\n"
                if "chat.completion.chunk" in r:
                    add("chat_sse", sse, src, title + " (response)")
                elif "response.created" in r:
                    add("resp_sse", sse, src, title + " (response)")

# Gemini: executed outputs of the official cookbook REST notebooks
dec = json.JSONDecoder()
for path in sorted(glob.glob(os.path.join(root, "gem", "*.ipynb"))):
    name = os.path.basename(path).split("_rest_")[-1]
    src = "https://github.com/google-gemini/cookbook/blob/main/quickstarts/rest/" + name
    nb = json.load(open(path, encoding="utf-8"))
    for ci, cell in enumerate(nb["cells"]):
        if cell["cell_type"] != "code":
            continue
        for o in cell.get("outputs", []):
            t = "".join(o.get("text", [])) if "text" in o else "".join(o.get("data", {}).get("text/plain", []))
            if "candidates" not in t:
                continue
            if "data: {" in t:
                lines = [l for l in t.split("\n") if l.startswith("data: ")]
                add("gemini_sse", "\n\n".join(lines) + "\n\n", f"{src}#cell{ci}", name)
                continue
            i = 0
            while True:
                j = t.find("{", i)
                if j < 0:
                    break
                try:
                    v, end = dec.raw_decode(t, j)
                except Exception:
                    i = j + 1
                    continue
                if isinstance(v, dict) and "candidates" in v:
                    add("gemini_resp", v, f"{src}#cell{ci}", name)
                i = end

# dedupe per ptype on canonical form
seen = set()
uniq = []
for c in cands:
    key = (c["ptype"], json.dumps(c["payload"], sort_keys=True))
    if key in seen:
        continue
    seen.add(key)
    uniq.append(c)
with open(out, "w", encoding="utf-8") as f:
    for c in uniq:
        f.write(json.dumps(c, ensure_ascii=False) + "\n")
from collections import Counter
print(len(cands), "raw", len(uniq), "unique", Counter(c["ptype"] for c in uniq))
