import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useCommonConfigSnippet } from "@/components/providers/forms/hooks/useCommonConfigSnippet";
import { useCodexCommonConfig } from "@/components/providers/forms/hooks/useCodexCommonConfig";
import { useGeminiCommonConfig } from "@/components/providers/forms/hooks/useGeminiCommonConfig";

/**
 * CCS-244: a stored commonConfigEnabled (or a user toggle) is an explicit
 * choice. Finding the snippet's keys in the config must not turn it back on;
 * only providers without the flag infer it.
 */

const getCommonConfigSnippetMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api", () => ({
  configApi: {
    getCommonConfigSnippet: (...args: unknown[]) =>
      getCommonConfigSnippetMock(...args),
    setCommonConfigSnippet: vi.fn(),
    extractCommonConfigSnippet: vi.fn(),
    updateTomlCommonConfigSnippet: vi.fn(),
  },
}));

const SNIPPETS: Record<string, string> = {
  claude: '{\n  "includeCoAuthoredBy": false\n}',
  codex: "[tui]\nnotifications = true\n",
  gemini: '{"HTTPS_PROXY": "http://127.0.0.1:7890"}',
};

beforeEach(() => {
  getCommonConfigSnippetMock.mockImplementation(
    async (app: string) => SNIPPETS[app],
  );
});

/** Let pending effects, promises and the hooks' setTimeout(0) resets run. */
const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 10));
  });

// ---------- Claude ----------

const claudeSettings = {
  env: { ANTHROPIC_BASE_URL: "https://api.example.com" },
  includeCoAuthoredBy: false,
};
const claudeConfig = JSON.stringify(claudeSettings, null, 2);
const claudeInitialData = { settingsConfig: claudeSettings };

function renderClaude(initialEnabled: boolean | undefined) {
  const onConfigChange = vi.fn();
  const view = renderHook(
    ({ config }: { config: string }) =>
      useCommonConfigSnippet({
        settingsConfig: config,
        onConfigChange,
        initialData: claudeInitialData,
        initialEnabled,
      }),
    { initialProps: { config: claudeConfig } },
  );
  return { ...view, onConfigChange };
}

// ---------- Codex ----------

const codexConfig = 'model = "gpt-5"\n\n[tui]\nnotifications = true\n';
const codexInitialData = { settingsConfig: { config: codexConfig } };

function renderCodex(initialEnabled: boolean | undefined) {
  const onConfigChange = vi.fn();
  const view = renderHook(
    ({ config }: { config: string }) =>
      useCodexCommonConfig({
        codexConfig: config,
        onConfigChange,
        initialData: codexInitialData,
        initialEnabled,
      }),
    { initialProps: { config: codexConfig } },
  );
  return { ...view, onConfigChange };
}

// ---------- Gemini ----------

const envStringToObj = (text: string) =>
  Object.fromEntries(
    text
      .split("\n")
      .filter((line) => line.includes("="))
      .map((line) => {
        const index = line.indexOf("=");
        return [line.slice(0, index), line.slice(index + 1)];
      }),
  ) as Record<string, string>;
const envObjToString = (env: Record<string, unknown>) =>
  Object.entries(env)
    .map(([key, value]) => `${key}=${String(value)}`)
    .join("\n");

const geminiEnv = {
  GEMINI_API_KEY: "g-key",
  HTTPS_PROXY: "http://127.0.0.1:7890",
};
const geminiInitialData = { settingsConfig: { env: geminiEnv } };

function renderGemini(initialEnabled: boolean | undefined) {
  const onEnvChange = vi.fn();
  const view = renderHook(
    ({ env }: { env: string }) =>
      useGeminiCommonConfig({
        envValue: env,
        onEnvChange,
        envStringToObj,
        envObjToString,
        initialData: geminiInitialData,
        initialEnabled,
      }),
    { initialProps: { env: envObjToString(geminiEnv) } },
  );
  return { ...view, onEnvChange };
}

describe("explicit commonConfigEnabled=false is kept (CCS-244)", () => {
  it("Claude: stays off after loading and after config edits", async () => {
    const { result, rerender, onConfigChange } = renderClaude(false);
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await settle();
    expect(result.current.useCommonConfig).toBe(false);

    rerender({
      config: JSON.stringify(
        { ...claudeSettings, model: "claude-sonnet" },
        null,
        2,
      ),
    });
    await settle();
    expect(result.current.useCommonConfig).toBe(false);
    expect(onConfigChange).not.toHaveBeenCalled();
  });

  it("Codex: stays off after loading and after config edits", async () => {
    const { result, rerender, onConfigChange } = renderCodex(false);
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await settle();
    expect(result.current.useCommonConfig).toBe(false);

    rerender({ config: `${codexConfig}\n[history]\npersistence = "none"\n` });
    await settle();
    expect(result.current.useCommonConfig).toBe(false);
    expect(onConfigChange).not.toHaveBeenCalled();
  });

  it("Gemini: stays off after loading and after env edits", async () => {
    const { result, rerender, onEnvChange } = renderGemini(false);
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await settle();
    expect(result.current.useCommonConfig).toBe(false);

    rerender({
      env: envObjToString({ ...geminiEnv, GEMINI_MODEL: "gemini-pro" }),
    });
    await settle();
    expect(result.current.useCommonConfig).toBe(false);
    expect(onEnvChange).not.toHaveBeenCalled();
  });
});

describe("providers without the flag still infer it (CCS-244)", () => {
  it.each([
    ["Claude", () => renderClaude(undefined)],
    ["Codex", () => renderCodex(undefined)],
    ["Gemini", () => renderGemini(undefined)],
  ])("%s: turns on when the config contains the snippet", async (_, run) => {
    const { result } = run();
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await waitFor(() => expect(result.current.useCommonConfig).toBe(true));
  });

  it("Claude: a user toggle is kept even if the snippet keys come back", async () => {
    const { result, rerender, onConfigChange } = renderClaude(undefined);
    await waitFor(() => expect(result.current.useCommonConfig).toBe(true));

    act(() => result.current.handleCommonConfigToggle(false));
    const withoutSnippet = onConfigChange.mock.calls.at(-1)?.[0] as string;
    expect(JSON.parse(withoutSnippet)).not.toHaveProperty(
      "includeCoAuthoredBy",
    );
    rerender({ config: withoutSnippet });
    await settle();

    // The user types the key back by hand: the toggle stays off.
    rerender({ config: claudeConfig });
    await settle();
    expect(result.current.useCommonConfig).toBe(false);
  });
});

describe("providers without the flag re-infer it after config edits (CCS-244 follow-up)", () => {
  it("Claude: off without the snippet, on once the config contains it", async () => {
    const withoutSnippet = { env: claudeSettings.env };
    const onConfigChange = vi.fn();
    const { result, rerender } = renderHook(
      ({ config }: { config: string }) =>
        useCommonConfigSnippet({
          settingsConfig: config,
          onConfigChange,
          initialData: { settingsConfig: withoutSnippet },
          initialEnabled: undefined,
        }),
      { initialProps: { config: JSON.stringify(withoutSnippet, null, 2) } },
    );
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await settle();
    expect(result.current.useCommonConfig).toBe(false);

    rerender({ config: claudeConfig });
    await settle();
    expect(result.current.useCommonConfig).toBe(true);
    expect(onConfigChange).not.toHaveBeenCalled();
  });

  it("Codex: off without the snippet, on once the config contains it", async () => {
    const withoutSnippet = 'model = "gpt-5"\n';
    const onConfigChange = vi.fn();
    const { result, rerender } = renderHook(
      ({ config }: { config: string }) =>
        useCodexCommonConfig({
          codexConfig: config,
          onConfigChange,
          initialData: { settingsConfig: { config: withoutSnippet } },
          initialEnabled: undefined,
        }),
      { initialProps: { config: withoutSnippet } },
    );
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await settle();
    expect(result.current.useCommonConfig).toBe(false);

    rerender({ config: codexConfig });
    await settle();
    expect(result.current.useCommonConfig).toBe(true);
    expect(onConfigChange).not.toHaveBeenCalled();
  });

  it("Gemini: off without the snippet, on once the env contains it", async () => {
    const withoutSnippet = { GEMINI_API_KEY: "g-key" };
    const onEnvChange = vi.fn();
    const { result, rerender } = renderHook(
      ({ env }: { env: string }) =>
        useGeminiCommonConfig({
          envValue: env,
          onEnvChange,
          envStringToObj,
          envObjToString,
          initialData: { settingsConfig: { env: withoutSnippet } },
          initialEnabled: undefined,
        }),
      { initialProps: { env: envObjToString(withoutSnippet) } },
    );
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await settle();
    expect(result.current.useCommonConfig).toBe(false);

    rerender({ env: envObjToString(geminiEnv) });
    await settle();
    expect(result.current.useCommonConfig).toBe(true);
    expect(onEnvChange).not.toHaveBeenCalled();
  });

  it("Codex: the comment-only default snippet is never inferred as on", async () => {
    getCommonConfigSnippetMock.mockImplementation(async (app: string) =>
      app === "codex"
        ? "# Common Codex config\n# Add your common TOML configuration here"
        : SNIPPETS[app],
    );
    const { result, rerender } = renderCodex(undefined);
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    await settle();
    expect(result.current.useCommonConfig).toBe(false);

    rerender({ config: `${codexConfig}\n[history]\npersistence = "none"\n` });
    await settle();
    expect(result.current.useCommonConfig).toBe(false);
  });
});
