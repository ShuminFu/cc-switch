"""Download the vendor documentation the recorded corpus was harvested from.

Usage: python3 fetch_vendor_docs.py <out_dir>

Writes:
  <out_dir>/anth/*.md            Anthropic docs pages (Markdown export), from llms.txt
  <out_dir>/docs.claude.com_en_api_messages-examples.md, ..._messages.md
  <out_dir>/openai_openapi.yaml  OpenAI OpenAPI spec (x-oaiMeta examples)
  <out_dir>/gem/*.ipynb          Gemini cookbook REST notebooks (executed outputs)

The pages change over time, so a rerun may yield different candidates; the
committed corpus records the exact source of every case.
"""
import os
import re
import sys
import urllib.request

out = sys.argv[1]
os.makedirs(os.path.join(out, "anth"), exist_ok=True)
os.makedirs(os.path.join(out, "gem"), exist_ok=True)


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "cc-switch-corpus-fetch"})
    return urllib.request.urlopen(req, timeout=60).read()


def save(url, path):
    try:
        data = get(url)
    except Exception as error:  # noqa: BLE001 - report and continue
        print(url, "ERR", error)
        return
    with open(path, "wb") as f:
        f.write(data)
    print(url, "OK", len(data))


def flat(url):
    return url.split("://", 1)[1].replace("/", "_")[:150]


llms = get("https://docs.claude.com/llms.txt").decode("utf-8")
pages = sorted(
    {
        u.replace("https://platform.claude.com/docs/", "https://docs.claude.com/")
        for u in re.findall(r"https://[^)\s]*\.md", llms)
        if re.search(
            r"docs/en/(build-with-claude|agents-and-tools/tool-use"
            r"|test-and-evaluate/strengthen-guardrails/handle-streaming)",
            u,
        )
    }
)
for url in pages:
    save(url, os.path.join(out, "anth", flat(url)))
for url in (
    "https://docs.claude.com/en/api/messages-examples.md",
    "https://docs.claude.com/en/api/messages.md",
):
    save(url, os.path.join(out, flat(url)))

save(
    "https://raw.githubusercontent.com/openai/openai-openapi/master/openapi.yaml",
    os.path.join(out, "openai_openapi.yaml"),
)

COOKBOOK = "https://raw.githubusercontent.com/google-gemini/cookbook/main/quickstarts/rest/"
for name in (
    "Prompting_REST.ipynb",
    "Function_calling_REST.ipynb",
    "Function_calling_config_REST.ipynb",
    "Streaming_REST.ipynb",
    "System_instructions_REST.ipynb",
    "JSON_mode_REST.ipynb",
    "Safety_REST.ipynb",
    "Caching_REST.ipynb",
    "Video_REST.ipynb",
    "Audio_REST.ipynb",
    "Models_REST.ipynb",
    "Embeddings_REST.ipynb",
):
    save(COOKBOOK + name, os.path.join(out, "gem", flat(COOKBOOK + name)))
