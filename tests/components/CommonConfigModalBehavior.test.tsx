import { useState, type ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import CodexConfigEditor from "@/components/providers/forms/CodexConfigEditor";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { useCommonConfigSnippet } from "@/components/providers/forms/hooks/useCommonConfigSnippet";
import GeminiConfigEditor from "@/components/providers/forms/GeminiConfigEditor";
import { isCodexGoalModeEnabled } from "@/utils/providerConfigUtils";

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    title,
    onClose,
    children,
    footer,
  }: {
    isOpen: boolean;
    title: string;
    onClose: () => void;
    children: ReactNode;
    footer?: ReactNode;
  }) =>
    isOpen ? (
      <div data-testid="common-config-panel">
        <button type="button" onClick={onClose}>
          panel-close
        </button>
        <h2>{title}</h2>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
}));

const configApiMock = vi.hoisted(() => ({
  getCommonConfigSnippet: vi.fn(),
  setCommonConfigSnippet: vi.fn(),
  extractCommonConfigSnippet: vi.fn(),
}));

vi.mock("@/lib/api", () => ({ configApi: configApiMock }));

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

describe("Common config modals", () => {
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

  describe("Claude common config modal", () => {
    const savedSnippet = `{
  "includeCoAuthoredBy": false
}`;
    const initialSettings = JSON.stringify(
      { env: { ANTHROPIC_BASE_URL: "https://example.com" } },
      null,
      2,
    );

    function ClaudeHarness() {
      const [settingsConfig, setSettingsConfig] = useState(initialSettings);
      const [isModalOpen, setIsModalOpen] = useState(false);
      const {
        useCommonConfig,
        commonConfigSnippet,
        commonConfigError,
        handleCommonConfigToggle,
        handleCommonConfigSnippetChange,
        clearCommonConfigError,
      } = useCommonConfigSnippet({
        settingsConfig,
        onConfigChange: setSettingsConfig,
      });
      return (
        <>
          <output data-testid="settings-config">{settingsConfig}</output>
          <CommonConfigEditor
            value={settingsConfig}
            onChange={setSettingsConfig}
            useCommonConfig={useCommonConfig}
            onCommonConfigToggle={handleCommonConfigToggle}
            commonConfigSnippet={commonConfigSnippet}
            onCommonConfigSnippetChange={handleCommonConfigSnippetChange}
            commonConfigError={commonConfigError}
            onCommonConfigErrorClear={clearCommonConfigError}
            onEditClick={() => setIsModalOpen(true)}
            isModalOpen={isModalOpen}
            onModalClose={() => setIsModalOpen(false)}
          />
        </>
      );
    }

    const openModal = async () => {
      render(<ClaudeHarness />);
      await waitFor(() =>
        expect(configApiMock.getCommonConfigSnippet).toHaveBeenCalled(),
      );
      fireEvent.click(
        screen.getByRole("button", {
          name: /claudeConfig.editCommonConfig|编辑通用配置/,
        }),
      );
      const panel = await screen.findByTestId("common-config-panel");
      const editors = screen.getAllByLabelText("mock-editor");
      const modalEditor = editors.find((editor) => panel.contains(editor));
      if (!modalEditor) throw new Error("modal editor not found");
      await waitFor(() =>
        expect((modalEditor as HTMLTextAreaElement).value).toBe(savedSnippet),
      );
      return modalEditor as HTMLTextAreaElement;
    };

    beforeEach(() => {
      configApiMock.getCommonConfigSnippet.mockReset();
      configApiMock.setCommonConfigSnippet.mockReset();
      configApiMock.getCommonConfigSnippet.mockResolvedValue(savedSnippet);
      configApiMock.setCommonConfigSnippet.mockResolvedValue(undefined);
    });

    it("does not persist while typing and persists once on Save", async () => {
      const modalEditor = await openModal();

      fireEvent.change(modalEditor, { target: { value: "{}" } });
      fireEvent.change(modalEditor, { target: { value: '{"env": {}}' } });
      fireEvent.change(modalEditor, { target: { value: "" } });
      const next = '{"env": {"FOO": "bar"}}';
      fireEvent.change(modalEditor, { target: { value: next } });

      expect(configApiMock.setCommonConfigSnippet).not.toHaveBeenCalled();

      fireEvent.click(screen.getByRole("button", { name: "common.save" }));

      await waitFor(() =>
        expect(
          screen.queryByTestId("common-config-panel"),
        ).not.toBeInTheDocument(),
      );
      expect(configApiMock.setCommonConfigSnippet).toHaveBeenCalledTimes(1);
      expect(configApiMock.setCommonConfigSnippet).toHaveBeenCalledWith(
        "claude",
        next,
      );
      // The saved snippet is applied to the form config only after persisting.
      expect(
        JSON.parse(screen.getByTestId("settings-config").textContent ?? ""),
      ).toMatchObject({
        env: { FOO: "bar", ANTHROPIC_BASE_URL: "https://example.com" },
      });
    });

    it("Cancel restores the previous snippet without a backend call", async () => {
      const modalEditor = await openModal();
      const settingsBefore = screen.getByTestId("settings-config").textContent;

      fireEvent.change(modalEditor, { target: { value: "" } });
      fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

      await waitFor(() =>
        expect(
          screen.queryByTestId("common-config-panel"),
        ).not.toBeInTheDocument(),
      );
      expect(configApiMock.setCommonConfigSnippet).not.toHaveBeenCalled();
      expect(screen.getByTestId("settings-config").textContent).toBe(
        settingsBefore,
      );

      fireEvent.click(
        screen.getByRole("button", {
          name: /claudeConfig.editCommonConfig|编辑通用配置/,
        }),
      );
      const panel = await screen.findByTestId("common-config-panel");
      const reopened = screen
        .getAllByLabelText("mock-editor")
        .find((editor) => panel.contains(editor)) as HTMLTextAreaElement;
      expect(reopened.value).toBe(savedSnippet);
    });

    it("Save with invalid JSON keeps the modal open and persists nothing", async () => {
      const modalEditor = await openModal();

      fireEvent.change(modalEditor, { target: { value: '{"env": ' } });
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));

      const panel = await screen.findByTestId("common-config-panel");
      await waitFor(() =>
        expect(panel.textContent).toMatch(/invalidJsonField|JSON/),
      );
      expect(screen.getByTestId("common-config-panel")).toBeInTheDocument();
      expect(configApiMock.setCommonConfigSnippet).not.toHaveBeenCalled();
    });

    it("keeps the modal open when the backend save fails", async () => {
      configApiMock.setCommonConfigSnippet.mockRejectedValue("disk full");
      const modalEditor = await openModal();

      fireEvent.change(modalEditor, { target: { value: '{"a": 1}' } });
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));

      await waitFor(() =>
        expect(configApiMock.setCommonConfigSnippet).toHaveBeenCalledTimes(1),
      );
      expect(screen.getByTestId("common-config-panel")).toBeInTheDocument();
    });
  });
});
