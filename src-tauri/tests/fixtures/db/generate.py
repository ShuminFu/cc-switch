#!/usr/bin/env python3
"""Regenerate the shipped-release database fixtures (CCS-1410).

No databases written by the shipped apps were available, so each fixture is
built from the schema code of the release commit: the SQL statements of
`create_tables_on_conn` are read with `git show <commit>:.../schema.rs` and
executed in order (failing ALTER TABLE statements are ignored, as the Rust
code does with `let _ =`), then a fixed set of rows is seeded and
`user_version` is set to the release's schema version.

Usage (from the repository root; needs the release commits in history):

    python3 src-tauri/tests/fixtures/db/generate.py
"""

import os
import re
import sqlite3
import subprocess

HERE = os.path.dirname(os.path.abspath(__file__))

# (file name, commit, schema version) of the shipped releases.
RELEASES = [
    ("v3.16.5.db", "6d2ee247", 12),
    ("v3.17.0.db", "c154d30b", 13),
]

STRING_RE = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S)
SQL_PREFIXES = ("CREATE", "INSERT", "ALTER", "DROP", "DELETE")


def create_tables_sql(commit):
    source = subprocess.check_output(
        ["git", "show", f"{commit}:src-tauri/src/database/schema.rs"], text=True
    )
    start = source.index("fn create_tables_on_conn")
    end = source.index("fn apply_schema_migrations", start)
    body = source[start:end]
    statements = []
    for match in STRING_RE.finditer(body):
        text = re.sub(r"\\\n\s*", "", match.group(1)).replace('\\"', '"')
        if text.lstrip().upper().startswith(SQL_PREFIXES):
            statements.append(text)
    return statements


SEED = """
INSERT INTO providers (id, app_type, name, settings_config, website_url,
    category, created_at, sort_index, notes, meta, is_current, in_failover_queue)
VALUES
  ('fixture-claude', 'claude', 'Fixture Claude',
   '{"env":{"ANTHROPIC_BASE_URL":"https://api.example.com","ANTHROPIC_AUTH_TOKEN":"sk-fixture-claude-0001"}}',
   'https://example.com', 'third_party', 1700000000000, 1, 'kept note', '{}', 1, 1),
  ('fixture-claude-2', 'claude', 'Fixture Claude Backup',
   '{"env":{"ANTHROPIC_BASE_URL":"https://backup.example.com"}}',
   NULL, 'custom', 1700000000001, 2, NULL, '{}', 0, 1),
  ('fixture-codex', 'codex', 'Fixture Codex',
   '{"auth":{"OPENAI_API_KEY":"sk-fixture-codex-0001"},"config":"model = \\"gpt-5\\"\\n"}',
   NULL, 'third_party', 1700000000002, 1, NULL, '{}', 1, 0),
  ('fixture-gemini', 'gemini', 'Fixture Gemini',
   '{"env":{"GEMINI_API_KEY":"fixture-gemini-key"}}',
   NULL, 'third_party', 1700000000003, 1, NULL, '{}', 1, 0);
INSERT INTO provider_endpoints (provider_id, app_type, url, added_at)
VALUES ('fixture-claude', 'claude', 'https://mirror.example.com', 1700000000100);
INSERT INTO mcp_servers (id, name, server_config, description, tags,
    enabled_claude, enabled_codex, enabled_gemini)
VALUES ('fixture-mcp', 'Fixture MCP', '{"command":"npx","args":["fixture-mcp"]}',
    'fixture server', '["fixture"]', 1, 1, 0);
INSERT INTO prompts (id, app_type, name, content, enabled, created_at, updated_at)
VALUES ('fixture-prompt', 'claude', 'Fixture Prompt', '# Fixture', 1, 1700000000, 1700000000);
INSERT INTO settings (key, value) VALUES ('fixture_setting', 'kept'),
    ('current_profile_id_claude', 'fixture-profile');
INSERT INTO profiles (id, name, payload, sort_order, created_at, updated_at)
VALUES ('fixture-profile', 'Fixture Profile', '{"claude":{"providerId":"fixture-claude"}}',
    0, 1700000000, 1700000000);
INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
    input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
VALUES
  ('fixture-req-1', 'fixture-claude', 'claude', 'claude-sonnet-4-5', 100, 50, '0.001', 120, 200, 1700000000),
  ('fixture-req-2', 'fixture-codex', 'codex', 'gpt-5', 200, 80, '0.002', 300, 200, 1700000001),
  ('fixture-req-3', 'fixture-claude', 'claude', 'claude-sonnet-4-5', 10, 0, '0', 40, 500, 1700000002);
UPDATE proxy_config SET enabled = 1, max_retries = 7 WHERE app_type = 'claude';
"""


def build(name, commit, version):
    path = os.path.join(HERE, name)
    if os.path.exists(path):
        os.remove(path)
    conn = sqlite3.connect(path)
    for statement in create_tables_sql(commit):
        try:
            conn.execute(statement)
        except sqlite3.OperationalError as error:
            if not statement.lstrip().upper().startswith("ALTER"):
                raise RuntimeError(f"{name}: {error}\n{statement}") from error
    conn.executescript(SEED)
    conn.execute(f"PRAGMA user_version = {version}")
    conn.commit()
    conn.execute("VACUUM")
    conn.close()
    print(f"wrote {path}")


if __name__ == "__main__":
    for release in RELEASES:
        build(*release)
