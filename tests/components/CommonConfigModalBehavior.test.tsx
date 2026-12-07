import { useCallback, useRef, useState, type ReactNode } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import CodexConfigEditor from "@/components/providers/forms/CodexConfigEditor";
import GeminiConfigEditor from "@/components/providers/forms/GeminiConfigEditor";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { useCommonConfigSnippet } from "@/components/providers/forms/hooks/useCommonConfigSnippet";
import { isCodexGoalModeEnabled } from "@/utils/providerConfigUtils";

const getCommonConfigSnippetMock = vi.hoisted(() => vi.fn());
const setCommonConfigSnippetMock = vi.hoisted(() => vi.fn());
const extractCommonConfigSnippetMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    configApi: {
      ...actual.configApi,
      getCommonConfigSnippet: getCommonConfigSnippetMock,
      setCommonConfigSnippet: setCommonConfigSnippetMock,
      extractCommonConfigSnippet: extractCommonConfigSnippetMock,
    },
  };
});

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    title,
    onClose,
    children,
    footer,
    isDirty,
    onSave,
  }: {
    isOpen: boolean;
    title: string;
    onClose: () => void;
    children: ReactNode;
    footer?: ReactNode;
    isDirty?: boolean;
    onSave?: () => void | Promise<unknown>;
  }) =>
    isOpen ? (
      <div data-testid="common-config-panel" data-dirty={String(!!isDirty)}>
        <button type="button" onClick={onClose}>
          panel-close
        </button>
        {onSave && (
          <button type="button" onClick={() => void onSave()}>
            panel-mod-s
          </button>
        )}
        <h2>{title}</h2>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      value={value}
      onChange={(event) => onChange(event.target.value)}
      aria-label="mock-editor"
    />
  ),
}));

const pretty = (value: unknown) => JSON.stringify(value, null, 2);

const SAVED_SNIPPET = pretty({ env: { COMMON_FLAG: "1" } });
// Snippet error paragraphs (modal and editor); asserted by presence only so a
// wording change does not break these tests.
const snippetErrors = () =>
  Array.from(document.querySelectorAll("p.text-red-500")).filter((el) =>
    el.textContent?.trim(),
  );

/** Claude editor wired to the real snippet hook, as ProviderForm does. */
function ClaudeHarness({ initialConfig }: { initialConfig: string }) {
  const [config, setConfig] = useState(initialConfig);
  const configRef = useRef(config);
  const [isModalOpen, setIsModalOpen] = useState(false);
  const handleConfigChange = useCallback((next: string) => {
    configRef.current = next;
    setConfig(next);
  }, []);
  const [initialData] = useState(() => ({
    settingsConfig: JSON.parse(initialConfig) as Record<string, unknown>,
  }));
  const getSettingsConfig = useCallback(() => configRef.current, []);

  const {
    useCommonConfig,
    commonConfigSnippet,
    commonConfigError,
    isLoading,
    handleCommonConfigToggle,
    saveCommonConfigSnippet,
    clearCommonConfigError,
    isExtracting,
    handleExtract,
  } = useCommonConfigSnippet({
    settingsConfig: config,
    getSettingsConfig,
    onConfigChange: handleConfigChange,
    initialData,
  });

  return (
    <>
      <CommonConfigEditor
        value={config}
        onChange={handleConfigChange}
        useCommonConfig={useCommonConfig}
        onCommonConfigToggle={handleCommonConfigToggle}
        commonConfigSnippet={commonConfigSnippet}
        onCommonConfigSnippetSave={saveCommonConfigSnippet}
        onCommonConfigErrorClear={clearCommonConfigError}
        commonConfigError={commonConfigError}
        onEditClick={() => setIsModalOpen(true)}
        isModalOpen={isModalOpen}
        onModalClose={() => setIsModalOpen(false)}
        onExtract={handleExtract}
        isExtracting={isExtracting}
      />
      <output data-testid="form-config">{config}</output>
      <output data-testid="saved-snippet">{commonConfigSnippet}</output>
      <output data-testid="loaded">{String(!isLoading)}</output>
    </>
  );
}

const renderClaude = async (
  initialConfig = pretty({
    env: { ANTHROPIC_AUTH_TOKEN: "sk", COMMON_FLAG: "1" },
  }),
) => {
  render(<ClaudeHarness initialConfig={initialConfig} />);
  await waitFor(() =>
    expect(screen.getByTestId("loaded")).toHaveTextContent("true"),
  );
};

const openClaudeModal = () => {
  fireEvent.click(
    screen.getByRole("button", {
      name: /claudeConfig.editCommonConfig|编辑通用配置/,
    }),
  );
  expect(screen.getByTestId("common-config-panel")).toBeInTheDocument();
};

const snippetEditor = () =>
  screen.getByTestId("common-config-panel").querySelector("textarea")!;

const typeSnippet = (texts: string[]) => {
  for (const text of texts) {
    fireEvent.change(snippetEditor(), { target: { value: text } });
  }
};

const formConfig = () =>
  JSON.parse(screen.getByTestId("form-config").textContent ?? "{}");

describe("Common config modals", () => {
  beforeEach(() => {
    getCommonConfigSnippetMock.mockResolvedValue(SAVED_SNIPPET);
    setCommonConfigSnippetMock.mockResolvedValue(true);
    extractCommonConfigSnippetMock.mockResolvedValue("{}");
  });

  it("claude snippet modal persists only on Save", async () => {
    await renderClaude();
    openClaudeModal();

    // Every intermediate text is valid JSON: none of them may be persisted.
    const finalText = pretty({ env: { OTHER_COMMON: "2" } });
    typeSnippet([
      "{}",
      '{"env":{}}',
      '{"env":{"OTHER_COMMON":"2"}}',
      finalText,
    ]);
    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
    expect(formConfig().env).toEqual({
      ANTHROPIC_AUTH_TOKEN: "sk",
      COMMON_FLAG: "1",
    });
    expect(screen.getByTestId("common-config-panel")).toHaveAttribute(
      "data-dirty",
      "true",
    );

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    });

    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCommonConfigSnippetMock).toHaveBeenCalledTimes(1);
    expect(setCommonConfigSnippetMock).toHaveBeenCalledWith(
      "claude",
      finalText,
    );
    // The form swaps the old snippet for the new one once.
    expect(formConfig().env).toEqual({
      ANTHROPIC_AUTH_TOKEN: "sk",
      OTHER_COMMON: "2",
    });
    expect(screen.getByTestId("saved-snippet").textContent).toBe(finalText);
  });

  it("claude snippet modal saves with Mod+S through the panel", async () => {
    await renderClaude();
    openClaudeModal();
    const finalText = pretty({ env: { OTHER_COMMON: "2" } });
    typeSnippet([finalText]);

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "panel-mod-s" }));
    });

    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCommonConfigSnippetMock).toHaveBeenCalledTimes(1);
    expect(setCommonConfigSnippetMock).toHaveBeenCalledWith(
      "claude",
      finalText,
    );
  });

  it("claude snippet modal Cancel discards draft", async () => {
    await renderClaude();

    for (const closeButton of ["common.cancel", "panel-close"]) {
      openClaudeModal();
      expect(snippetEditor().value).toBe(SAVED_SNIPPET);
      expect(screen.getByTestId("common-config-panel")).toHaveAttribute(
        "data-dirty",
        "false",
      );

      typeSnippet(["{}", pretty({ env: { DISCARDED: "x" } })]);
      fireEvent.click(screen.getByRole("button", { name: closeButton }));
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument();

      // Reopening shows the last saved snippet.
      openClaudeModal();
      expect(snippetEditor().value).toBe(SAVED_SNIPPET);
      fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    }

    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
    expect(formConfig().env).toEqual({
      ANTHROPIC_AUTH_TOKEN: "sk",
      COMMON_FLAG: "1",
    });
  });

  it("claude snippet modal keeps open on invalid JSON", async () => {
    await renderClaude();
    openClaudeModal();
    typeSnippet(['{ "env": ']);

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    });

    expect(screen.getByTestId("common-config-panel")).toBeInTheDocument();
    expect(snippetEditor().value).toBe('{ "env": ');
    expect(snippetErrors()).toHaveLength(1);
    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();

    // Cancel discards the draft and clears the error.
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(snippetErrors()).toHaveLength(0);
    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
  });

  it("extract fills the draft without persisting", async () => {
    const extracted = pretty({ includeCoAuthoredBy: false });
    extractCommonConfigSnippetMock.mockResolvedValue(extracted);
    await renderClaude();
    openClaudeModal();

    await act(async () => {
      fireEvent.click(
        screen.getByRole("button", {
          name: /claudeConfig.extractFromCurrent|从编辑内容提取/,
        }),
      );
    });

    await waitFor(() => expect(snippetEditor().value).toBe(extracted));
    expect(extractCommonConfigSnippetMock).toHaveBeenCalledTimes(1);
    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
    expect(screen.getByTestId("saved-snippet").textContent).toBe(SAVED_SNIPPET);

    // Extract followed by Cancel persists nothing.
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(setCommonConfigSnippetMock).not.toHaveBeenCalled();
    openClaudeModal();
    expect(snippetEditor().value).toBe(SAVED_SNIPPET);
  });

  it("claude snippet modal saves an empty text as '' and turns the toggle off", async () => {
    await renderClaude();
    expect(
      screen.getByRole("checkbox", {
        name: /claudeConfig.writeCommonConfig|应用通用配置/,
      }),
    ).toBeChecked();
    openClaudeModal();
    typeSnippet([""]);

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    });

    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCommonConfigSnippetMock).toHaveBeenCalledTimes(1);
    expect(setCommonConfigSnippetMock).toHaveBeenCalledWith("claude", "");
    expect(
      screen.getByRole("checkbox", {
        name: /claudeConfig.writeCommonConfig|应用通用配置/,
      }),
    ).not.toBeChecked();
    expect(formConfig().env).toEqual({ ANTHROPIC_AUTH_TOKEN: "sk" });
  });

  it("keeps the Codex common config modal closed after user closes it with an error present", async () => {
    render(
      <CodexConfigEditor
        authValue="{}"
        configValue=""
        onAuthChange={() => {}}
        onConfigChange={() => {}}
        useCommonConfig={false}
        onCommonConfigToggle={() => {}}
        commonConfigSnippet={`base_url = "https://example.com"`}
        onCommonConfigSnippetChange={() => false}
        onCommonConfigErrorClear={() => {}}
        commonConfigError="Invalid TOML"
        authError=""
        configError=""
      />,
    );

    expect(screen.queryByTestId("common-config-panel")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", {
        name: /codexConfig.editCommonConfig|编辑通用配置/,
      }),
    );

    expect(screen.getByTestId("common-config-panel")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
  });

  it("toggles Codex Goal mode in config.toml from the provider editor", () => {
    const onConfigChange = vi.fn();
    const configValue = [
      'model_provider = "custom"',
      'model = "gpt-5.4"',
      "",
      "[model_providers.custom]",
      'name = "custom"',
      "",
    ].join("\n");

    render(
      <CodexConfigEditor
        authValue="{}"
        configValue={configValue}
        onAuthChange={() => {}}
        onConfigChange={onConfigChange}
        useCommonConfig={false}
        onCommonConfigToggle={() => {}}
        commonConfigSnippet=""
        onCommonConfigSnippetChange={() => true}
        onCommonConfigErrorClear={() => {}}
        commonConfigError=""
        authError=""
        configError=""
      />,
    );

    const goalToggle = screen.getByRole("checkbox", {
      name: "codexConfig.enableGoalMode",
    });

    expect(goalToggle).not.toBeChecked();

    fireEvent.click(goalToggle);

    const enabledConfig = onConfigChange.mock.lastCall?.[0] ?? "";
    expect(isCodexGoalModeEnabled(enabledConfig)).toBe(true);

    fireEvent.click(goalToggle);

    const disabledConfig = onConfigChange.mock.lastCall?.[0] ?? "";
    expect(isCodexGoalModeEnabled(disabledConfig)).toBe(false);
    expect(disabledConfig).not.toContain("goals = true");
  });

  it("keeps the Gemini common config modal closed after user closes it with an error present", async () => {
    render(
      <GeminiConfigEditor
        envValue="{}"
        configValue="{}"
        onEnvChange={() => {}}
        onConfigChange={() => {}}
        useCommonConfig={false}
        onCommonConfigToggle={() => {}}
        commonConfigSnippet={`{"GEMINI_MODEL":"gemini-2.5-pro"}`}
        onCommonConfigSnippetChange={() => false}
        onCommonConfigErrorClear={() => {}}
        commonConfigError="Invalid JSON"
        envError=""
        configError=""
      />,
    );

    expect(screen.queryByTestId("common-config-panel")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", {
        name: /geminiConfig.editCommonConfig|编辑通用配置/,
      }),
    );

    expect(screen.getByTestId("common-config-panel")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
  });
});
