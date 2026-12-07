import { describe, expect, it } from "vitest";
import {
  hasCommonConfigSnippet,
  updateCommonConfigSnippet,
} from "@/utils/providerConfigUtils";

// Frontend counterparts of the backend CONFIG-04 rules
// (`src-tauri/src/services/provider/live.rs`: json_deep_merge / json_deep_remove).

const pretty = (value: unknown) => JSON.stringify(value, null, 2);

const apply = (config: unknown, snippet: unknown) => {
  const result = updateCommonConfigSnippet(
    pretty(config),
    pretty(snippet),
    true,
  );
  expect(result.error).toBeFalsy();
  return JSON.parse(result.updatedConfig);
};

const strip = (config: unknown, snippet: unknown) => {
  const result = updateCommonConfigSnippet(
    pretty(config),
    pretty(snippet),
    false,
  );
  expect(result.error).toBeFalsy();
  return JSON.parse(result.updatedConfig);
};

const has = (config: unknown, snippet: unknown) =>
  hasCommonConfigSnippet(pretty(config), pretty(snippet));

describe("updateCommonConfigSnippet (enable = merge)", () => {
  it.each([
    {
      name: "appends snippet items after provider-only items",
      config: { permissions: { allow: ["Bash(ls)"] } },
      snippet: { permissions: { allow: ["Read"] } },
      expected: { permissions: { allow: ["Bash(ls)", "Read"] } },
    },
    {
      name: "keeps target order and skips exactly equal items",
      config: { permissions: { allow: ["Read", "Bash(ls)"] } },
      snippet: { permissions: { allow: ["Grep", "Read"] } },
      expected: { permissions: { allow: ["Read", "Bash(ls)", "Grep"] } },
    },
    {
      name: "uses multiset matching for duplicate snippet items",
      config: { permissions: { allow: ["Read", "Bash(ls)"] } },
      snippet: { permissions: { allow: ["Read", "Read", "Grep"] } },
      expected: {
        permissions: { allow: ["Read", "Bash(ls)", "Read", "Grep"] },
      },
    },
    {
      name: "dedupes object items regardless of key order",
      config: { hooks: { Stop: [{ type: "command", command: "a.sh" }] } },
      snippet: { hooks: { Stop: [{ command: "a.sh", type: "command" }] } },
      expected: { hooks: { Stop: [{ type: "command", command: "a.sh" }] } },
    },
    {
      name: "merges nested env objects",
      config: { env: { ANTHROPIC_AUTH_TOKEN: "sk", MANUAL: "m" } },
      snippet: { env: { COMMON_FLAG: "1" }, includeCoAuthoredBy: false },
      expected: {
        env: { ANTHROPIC_AUTH_TOKEN: "sk", MANUAL: "m", COMMON_FLAG: "1" },
        includeCoAuthoredBy: false,
      },
    },
    {
      name: "snippet scalars win",
      config: { includeCoAuthoredBy: true, env: { FLAG: "provider" } },
      snippet: { includeCoAuthoredBy: false, env: { FLAG: "snippet" } },
      expected: { includeCoAuthoredBy: false, env: { FLAG: "snippet" } },
    },
    {
      name: "replaces atomic argv arrays whole",
      config: {
        tool: { args: ["--port", "1"], command: ["node", "b.js"] },
        notify: ["python3", "b.py"],
      },
      snippet: {
        tool: { args: ["--port", "2"], command: ["node", "a.js"] },
        notify: ["python3", "a.py"],
      },
      expected: {
        tool: { args: ["--port", "2"], command: ["node", "a.js"] },
        notify: ["python3", "a.py"],
      },
    },
    {
      name: "replaces a non-array value with the snippet array",
      config: { permissions: { allow: "Read" } },
      snippet: { permissions: { allow: ["Read"] } },
      expected: { permissions: { allow: ["Read"] } },
    },
  ])("$name", ({ config, snippet, expected }) => {
    const once = apply(config, snippet);
    expect(once).toEqual(expected);
    // Applying again adds nothing.
    expect(apply(once, snippet)).toEqual(once);
  });

  it("does not alias snippet arrays into the result", () => {
    const snippet = { permissions: { allow: ["Read"] } };
    const merged = apply({}, snippet);
    merged.permissions.allow.push("Other");
    expect(snippet.permissions.allow).toEqual(["Read"]);
  });
});

describe("updateCommonConfigSnippet (disable = strip)", () => {
  it.each([
    {
      name: "removes only the snippet items and keeps provider-only items",
      config: { permissions: { allow: ["Read", "B"] } },
      snippet: { permissions: { allow: ["B"] } },
      expected: { permissions: { allow: ["Read"] } },
    },
    {
      name: "removes a key that only the snippet had",
      config: {
        env: { ANTHROPIC_AUTH_TOKEN: "sk", COMMON_FLAG: "1" },
        includeCoAuthoredBy: false,
      },
      snippet: { env: { COMMON_FLAG: "1" }, includeCoAuthoredBy: false },
      expected: { env: { ANTHROPIC_AUTH_TOKEN: "sk" } },
    },
    {
      name: "deletes an array that becomes empty",
      config: { permissions: { allow: ["Read"], deny: ["Write(/etc)"] } },
      snippet: { permissions: { allow: ["Read"] } },
      expected: { permissions: { deny: ["Write(/etc)"] } },
    },
    {
      name: "keeps scalars that differ from the snippet",
      config: { includeCoAuthoredBy: true },
      snippet: { includeCoAuthoredBy: false },
      expected: { includeCoAuthoredBy: true },
    },
    {
      name: "removes atomic arrays only on exact equality",
      config: {
        tool: { args: ["--port", "1"], command: ["node", "a.js"] },
        notify: ["python3", "a.py", "--verbose"],
      },
      snippet: {
        tool: { args: ["--port", "2"], command: ["node", "a.js"] },
        notify: ["python3", "a.py"],
      },
      expected: {
        tool: { args: ["--port", "1"] },
        notify: ["python3", "a.py", "--verbose"],
      },
    },
  ])("$name", ({ config, snippet, expected }) => {
    expect(strip(config, snippet)).toEqual(expected);
  });

  it("round-trips disjoint provider and snippet (update(update(P,S,true),S,false) == P)", () => {
    const provider = {
      env: { ANTHROPIC_AUTH_TOKEN: "sk" },
      permissions: { allow: ["Bash(ls)"], deny: ["Write(/etc)"] },
      tool: { args: ["--a"] },
    };
    const snippet = {
      env: { COMMON_FLAG: "1" },
      permissions: { allow: ["Read", "Grep"], ask: ["WebFetch"] },
      includeCoAuthoredBy: false,
      notify: ["python3", "n.py"],
    };
    expect(strip(apply(provider, snippet), snippet)).toEqual(provider);
  });
});

describe("parity with the backend json_deep_merge/json_deep_remove reference tests", () => {
  // live.rs: claude_common_config_apply_unions_arrays_and_roundtrips
  it("unions arrays and round-trips", () => {
    const provider = {
      env: { ANTHROPIC_API_KEY: "sk-test" },
      permissions: { allow: ["Bash(ls)"], deny: ["Write(/etc)"] },
    };
    const snippet = {
      includeCoAuthoredBy: false,
      permissions: { allow: ["Read", "Grep"] },
    };

    const applied = apply(provider, snippet);
    expect(applied.permissions.allow).toEqual(["Bash(ls)", "Read", "Grep"]);
    expect(applied.permissions.deny).toEqual(["Write(/etc)"]);
    expect(applied.includeCoAuthoredBy).toBe(false);
    expect(strip(applied, snippet)).toEqual(provider);

    const edited = { permissions: { allow: ["Read", "Bash(ls)", "Grep"] } };
    const normalized = strip(edited, snippet);
    expect(normalized).toEqual({ permissions: { allow: ["Bash(ls)"] } });
    expect(apply(normalized, snippet).permissions.allow).toEqual([
      "Bash(ls)",
      "Read",
      "Grep",
    ]);
  });

  // live.rs: claude_common_config_strip_prefers_exact_hook_item
  it("strips the snippet's exact hook item before a richer provider item", () => {
    const provider = {
      hooks: {
        PreToolUse: [
          {
            matcher: "Bash",
            hooks: [
              { type: "command", command: "audit.sh" },
              { type: "command", command: "extra.sh" },
            ],
          },
        ],
      },
    };
    const snippet = {
      hooks: {
        PreToolUse: [
          {
            matcher: "Bash",
            hooks: [{ type: "command", command: "audit.sh" }],
          },
        ],
      },
    };

    const applied = apply(provider, snippet);
    expect(applied.hooks.PreToolUse).toHaveLength(2);
    expect(applied.hooks.PreToolUse[0]).toEqual(provider.hooks.PreToolUse[0]);
    expect(strip(applied, snippet)).toEqual(provider);

    // Without the snippet copy, the subset fallback strips the superset item.
    expect(strip(provider, snippet)).toEqual({});
  });

  // live.rs: common_config_apply_is_idempotent_for_arrays (Claude part)
  it("is idempotent for arrays", () => {
    const provider = { permissions: { allow: ["Read", "Bash(ls)"] } };
    const snippet = { permissions: { allow: ["Read", "Read", "Grep"] } };
    const once = apply(provider, snippet);
    expect(once.permissions.allow).toEqual([
      "Read",
      "Bash(ls)",
      "Read",
      "Grep",
    ]);
    expect(apply(once, snippet)).toEqual(once);
  });

  // live.rs: codex_common_config_notify_is_atomic (JSON args/command part)
  it("treats args/command as atomic", () => {
    const provider = {
      tool: { args: ["--port", "1"], command: ["node", "b.js"] },
    };
    const snippet = {
      tool: { args: ["--port", "2"], command: ["node", "a.js"] },
    };
    const applied = apply(provider, snippet);
    expect(applied.tool.args).toEqual(["--port", "2"]);
    expect(applied.tool.command).toEqual(["node", "a.js"]);
    expect(strip(provider, snippet)).toEqual(provider);
    expect(strip(applied, snippet)).toEqual({});
  });
});

describe("updateCommonConfigSnippet edge cases", () => {
  it("returns an error for an invalid snippet and leaves the config as is", () => {
    const config = pretty({ env: { A: "1" } });
    const result = updateCommonConfigSnippet(config, "{ not json", true);
    expect(result.error).toBeTruthy();
    expect(JSON.parse(result.updatedConfig)).toEqual({ env: { A: "1" } });
  });

  it("returns an error for a non-object snippet", () => {
    const result = updateCommonConfigSnippet("{}", "[1, 2]", true);
    expect(result.error).toBeTruthy();
  });

  it("returns an error and the original text for an invalid config", () => {
    const result = updateCommonConfigSnippet(
      "{ broken",
      pretty({ a: 1 }),
      true,
    );
    expect(result.error).toBeTruthy();
    expect(result.updatedConfig).toBe("{ broken");
  });

  it("treats an empty snippet as a no-op", () => {
    const result = updateCommonConfigSnippet(pretty({ a: 1 }), "  ", true);
    expect(result.error).toBeFalsy();
    expect(JSON.parse(result.updatedConfig)).toEqual({ a: 1 });
  });
});

describe("hasCommonConfigSnippet", () => {
  it.each([
    {
      name: "nested subset",
      config: { env: { A: "1", B: "2" }, theme: "dark" },
      snippet: { env: { A: "1" } },
      expected: true,
    },
    {
      name: "array multiset subset with extra provider items",
      config: { permissions: { allow: ["Read", "B"] } },
      snippet: { permissions: { allow: ["B"] } },
      expected: true,
    },
    {
      name: "array items in a different order",
      config: { permissions: { allow: ["Bash(ls)", "Read", "Grep"] } },
      snippet: { permissions: { allow: ["Grep", "Read"] } },
      expected: true,
    },
    {
      name: "duplicate snippet items need distinct targets",
      config: { permissions: { allow: ["Read"] } },
      snippet: { permissions: { allow: ["Read", "Read"] } },
      expected: false,
    },
    {
      name: "missing array item",
      config: { permissions: { allow: ["Bash(ls)"] } },
      snippet: { permissions: { allow: ["Read"] } },
      expected: false,
    },
    {
      name: "differing scalar",
      config: { env: { A: "2" } },
      snippet: { env: { A: "1" } },
      expected: false,
    },
    {
      name: "missing key",
      config: {},
      snippet: { includeCoAuthoredBy: false },
      expected: false,
    },
    {
      name: "atomic array equal",
      config: { notify: ["python3", "a.py"] },
      snippet: { notify: ["python3", "a.py"] },
      expected: true,
    },
    {
      name: "atomic array superset is not applied",
      config: { notify: ["python3", "a.py", "--verbose"] },
      snippet: { notify: ["python3", "a.py"] },
      expected: false,
    },
    {
      name: "atomic array reordered is not applied",
      config: { tool: { args: ["b", "a"] } },
      snippet: { tool: { args: ["a", "b"] } },
      expected: false,
    },
  ])("$name -> $expected", ({ config, snippet, expected }) => {
    expect(has(config, snippet)).toBe(expected);
  });

  it("returns false for invalid JSON, empty or non-object snippets", () => {
    expect(hasCommonConfigSnippet("{ broken", pretty({ a: 1 }))).toBe(false);
    expect(hasCommonConfigSnippet(pretty({ a: 1 }), "{ broken")).toBe(false);
    expect(hasCommonConfigSnippet(pretty({ a: 1 }), "   ")).toBe(false);
    expect(hasCommonConfigSnippet(pretty({ a: [1] }), "[1]")).toBe(false);
  });

  it("stays true after enabling, even with provider-only array items", () => {
    const snippet = { permissions: { allow: ["Read"] } };
    const merged = apply({ permissions: { allow: ["Bash(ls)"] } }, snippet);
    expect(has(merged, snippet)).toBe(true);
    // Adding an item to the provider array does not turn the toggle off.
    merged.permissions.allow.push("Extra");
    expect(has(merged, snippet)).toBe(true);
  });
});
