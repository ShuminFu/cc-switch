import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  claudeCommonConfigAdapter,
  codexCommonConfigAdapter,
  geminiCommonConfigAdapter,
} from "@/components/providers/forms/hooks/commonConfigAdapters";
import {
  useCommonConfig,
  type CommonConfigAdapter,
} from "@/components/providers/forms/hooks/useCommonConfig";

const getSnippet = vi.fn();
const setSnippet = vi.fn();
const extractSnippet = vi.fn();
const updateToml = vi.fn();

vi.mock("@/lib/api", () => ({
  configApi: {
    getCommonConfigSnippet: (...args: unknown[]) => getSnippet(...args),
    setCommonConfigSnippet: (...args: unknown[]) => setSnippet(...args),
    extractCommonConfigSnippet: (...args: unknown[]) => extractSnippet(...args),
    updateTomlCommonConfigSnippet: (...args: unknown[]) => updateToml(...args),
  },
}));

const envToObj = (text: string): Record<string, string> =>
  Object.fromEntries(
    text
      .split("\n")
      .filter((line) => line.includes("="))
      .map((line) => line.split("=") as [string, string]),
  );
const objToEnv = (env: Record<string, unknown>) =>
  Object.entries(env)
    .map(([k, v]) => `${k}=${String(v)}`)
    .join("\n");

interface Case {
  name: string;
  adapter: CommonConfigAdapter<unknown>;
  base: string;
  snippet: string;
  otherSnippet: string;
  /** Whether a config text contains the snippet. */
  contains: (config: string, snippet: string) => boolean;
  /** Stored settingsConfig of an edited provider holding `config`. */
  stored: (config: string) => Record<string, unknown>;
  invalidSnippet: string;
}

const cases: Case[] = [
  {
    name: "claude (JSON)",
    adapter: claudeCommonConfigAdapter as CommonConfigAdapter<unknown>,
    base: JSON.stringify({ env: { A: "1" } }, null, 2),
    snippet: JSON.stringify({ includeCoAuthoredBy: false }),
    otherSnippet: JSON.stringify({ alwaysThinkingEnabled: true }),
    contains: (config, snippet) => {
      const key = Object.keys(JSON.parse(snippet))[0];
      return key in JSON.parse(config);
    },
    stored: (config) => JSON.parse(config),
    invalidSnippet: "{ nope",
  },
  {
    name: "codex (TOML)",
    adapter: codexCommonConfigAdapter as CommonConfigAdapter<unknown>,
    base: 'model = "gpt-5"\n',
    snippet: "[tui]\nnotifications = true\n",
    otherSnippet: 'approval_policy = "never"\n',
    contains: (config, snippet) => config.includes(snippet.trim()),
    stored: (config) => ({ config }),
    invalidSnippet: "base_url = https://bad",
  },
  {
    name: "gemini (env)",
    adapter: geminiCommonConfigAdapter(
      envToObj,
      objToEnv,
    ) as CommonConfigAdapter<unknown>,
    base: "GEMINI_MODEL=pro",
    snippet: JSON.stringify({ HTTP_PROXY: "http://proxy" }),
    otherSnippet: JSON.stringify({ NO_PROXY: "localhost" }),
    contains: (config, snippet) =>
      Object.entries(JSON.parse(snippet) as Record<string, string>).every(
        ([k, v]) => envToObj(config)[k] === v,
      ),
    stored: (config) => ({ env: envToObj(config) }),
    invalidSnippet: JSON.stringify({ GEMINI_API_KEY: "secret" }),
  },
];

/** A controlled host: config changes feed back into the hook. */
function renderCommonConfig(
  adapter: CommonConfigAdapter<unknown>,
  initial: string,
  extra: { initialData?: { settingsConfig?: Record<string, unknown> } } = {},
) {
  let config = initial;
  const onConfigChange = vi.fn((next: string) => {
    config = next;
  });
  const view = renderHook(() =>
    useCommonConfig(adapter, { config, onConfigChange, ...extra }),
  );
  const sync = () => view.rerender();
  return { ...view, onConfigChange, current: () => config, sync };
}

describe.each(cases)("useCommonConfig with the $name adapter", (c) => {
  beforeEach(() => {
    getSnippet.mockReset().mockResolvedValue(c.snippet);
    setSnippet.mockReset().mockResolvedValue(undefined);
    extractSnippet.mockReset().mockResolvedValue("");
    updateToml
      .mockReset()
      .mockImplementation(
        async (config: string, snippet: string, enabled: boolean) =>
          enabled
            ? `${config.trimEnd()}\n${snippet}`
            : config.replace(`\n${snippet}`, ""),
      );
  });

  it("turns a stored snippet on for a new provider", async () => {
    const h = renderCommonConfig(c.adapter, c.base);
    await waitFor(() => expect(h.onConfigChange).toHaveBeenCalled());
    h.sync();
    expect(c.contains(h.current(), c.snippet)).toBe(true);
    expect(h.result.current.useCommonConfig).toBe(true);
  });

  it("infers the toggle for an edited provider and strips on toggle off", async () => {
    const t = ((key: string) => key) as never;
    const parsed = c.adapter.parse(c.snippet, t).value;
    const withSnippet = (
      await Promise.resolve(c.adapter.apply(c.base, c.snippet, parsed, true))
    ).updatedConfig;
    const h = renderCommonConfig(c.adapter, withSnippet, {
      initialData: { settingsConfig: c.stored(withSnippet) },
    });
    await waitFor(() => expect(h.result.current.isLoading).toBe(false));
    await waitFor(() => expect(h.result.current.useCommonConfig).toBe(true));
    expect(h.onConfigChange).not.toHaveBeenCalled();

    await act(async () => {
      await h.result.current.handleCommonConfigToggle(false);
    });
    h.sync();
    expect(c.contains(h.current(), c.snippet)).toBe(false);
    expect(h.result.current.useCommonConfig).toBe(false);
  });

  it("replaces the merged snippet when the snippet changes", async () => {
    const h = renderCommonConfig(c.adapter, c.base);
    await waitFor(() => expect(h.result.current.useCommonConfig).toBe(true));
    h.sync();

    let saved: boolean | undefined;
    await act(async () => {
      saved = await h.result.current.handleCommonConfigSnippetChange(
        c.otherSnippet,
      );
    });
    h.sync();
    expect(saved).toBe(true);
    expect(setSnippet).toHaveBeenLastCalledWith(
      c.adapter.storageKey,
      c.otherSnippet,
    );
    expect(c.contains(h.current(), c.otherSnippet)).toBe(true);
    expect(c.contains(h.current(), c.snippet)).toBe(false);
    expect(h.result.current.commonConfigSnippet).toBe(c.otherSnippet);
  });

  it("rejects an invalid snippet without saving it", async () => {
    const h = renderCommonConfig(c.adapter, c.base);
    await waitFor(() => expect(h.result.current.isLoading).toBe(false));
    setSnippet.mockClear();

    let saved: boolean | undefined;
    await act(async () => {
      saved = await h.result.current.handleCommonConfigSnippetChange(
        c.invalidSnippet,
      );
    });
    expect(saved).toBe(false);
    expect(setSnippet).not.toHaveBeenCalled();
    expect(h.result.current.commonConfigError).not.toBe("");
  });

  it("extracts a snippet from the current config and stores it", async () => {
    const h = renderCommonConfig(c.adapter, c.base);
    await waitFor(() => expect(h.result.current.isLoading).toBe(false));
    extractSnippet.mockResolvedValue(c.otherSnippet);

    await act(async () => {
      await h.result.current.handleExtract();
    });
    expect(extractSnippet).toHaveBeenCalledWith(c.adapter.storageKey, {
      settingsConfig: c.adapter.extractPayload(h.current()),
    });
    expect(h.result.current.commonConfigSnippet).toBe(c.otherSnippet);
    expect(setSnippet).toHaveBeenLastCalledWith(
      c.adapter.storageKey,
      c.otherSnippet,
    );
  });

  it("does nothing while disabled", async () => {
    const onConfigChange = vi.fn();
    const { result } = renderHook(() =>
      useCommonConfig(c.adapter, {
        config: c.base,
        onConfigChange,
        enabled: false,
      }),
    );
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    expect(getSnippet).not.toHaveBeenCalled();
    expect(onConfigChange).not.toHaveBeenCalled();
    expect(result.current.useCommonConfig).toBe(false);
  });
});

describe("common config hook sizes (CCS-1208)", () => {
  it("keeps each per-app hook within 120 lines", async () => {
    const { readFileSync } = await import("node:fs");
    const path = await import("node:path");
    for (const file of [
      "useCodexCommonConfig.ts",
      "useGeminiCommonConfig.ts",
      "useCommonConfigSnippet.ts",
    ]) {
      const source = readFileSync(
        path.resolve(
          __dirname,
          "../../src/components/providers/forms/hooks",
          file,
        ),
        "utf8",
      );
      expect(source.split("\n").length, file).toBeLessThanOrEqual(120);
    }
  });
});
