import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState, type ComponentProps, type PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CodexFormFields } from "@/components/providers/forms/CodexFormFields";
import { Form } from "@/components/ui/form";
import type { CodexCatalogModel } from "@/types";

const modelFetch = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", () => modelFetch);
vi.mock("@/components/ui/select", () => import("../utils/nativeSelectMock"));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("sonner", () => ({
  toast: { success: vi.fn(), info: vi.fn(), error: vi.fn() },
}));
vi.mock("@/components/providers/forms/EndpointSpeedTest", () => ({
  default: () => <div data-testid="speed-test" />,
}));

type Props = ComponentProps<typeof CodexFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function baseProps(overrides: Partial<Props> = {}): Props {
  return {
    codexApiKey: "sk-codex",
    onApiKeyChange: vi.fn(),
    category: "third_party",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    shouldShowSpeedTest: true,
    codexBaseUrl: "https://relay.example/v1",
    onBaseUrlChange: vi.fn(),
    isFullUrl: false,
    onFullUrlChange: vi.fn(),
    isEndpointModalOpen: false,
    onEndpointModalToggle: vi.fn(),
    autoSelect: false,
    onAutoSelectChange: vi.fn(),
    codexModel: "",
    onModelChange: vi.fn(),
    apiFormat: "openai_chat",
    onApiFormatChange: vi.fn(),
    anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
    onAnthropicAuthFieldChange: vi.fn(),
    impersonateClaudeCode: false,
    onImpersonateClaudeCodeChange: vi.fn(),
    maxOutputTokens: "",
    onMaxOutputTokensChange: vi.fn(),
    promptCacheRouting: "auto",
    onPromptCacheRoutingChange: vi.fn(),
    speedTestEndpoints: [],
    customUserAgent: "",
    onCustomUserAgentChange: vi.fn(),
    localProxyHeadersOverride: "",
    onLocalProxyHeadersOverrideChange: vi.fn(),
    localProxyBodyOverride: "",
    onLocalProxyBodyOverrideChange: vi.fn(),
    ...overrides,
  };
}

function renderFields(overrides: Partial<Props> = {}) {
  const props = baseProps(overrides);
  render(
    <FormShell>
      <CodexFormFields {...props} />
    </FormShell>,
  );
  return props;
}

describe("CodexFormFields", () => {
  beforeEach(() => {
    modelFetch.fetchModelsForConfig.mockReset();
    modelFetch.showFetchModelsError.mockReset();
  });

  it("edits the base URL and default model", () => {
    const props = renderFields();
    fireEvent.change(screen.getByDisplayValue("https://relay.example/v1"), {
      target: { value: "https://new.example/v1" },
    });
    expect(props.onBaseUrlChange).toHaveBeenCalledWith(
      "https://new.example/v1",
    );

    fireEvent.change(screen.getByLabelText("codexConfig.defaultModelLabel"), {
      target: { value: "gpt-5" },
    });
    expect(props.onModelChange).toHaveBeenCalledWith("gpt-5");
  });

  it("keeps advanced options collapsed for plain chat providers and switches the upstream format", async () => {
    const user = userEvent.setup();
    const props = renderFields();
    expect(
      screen.getByText("codexConfig.advancedSectionHint"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("codexConfig.upstreamFormatLabel"),
    ).not.toBeInTheDocument();

    await user.click(
      screen.getByRole("button", {
        name: /providerForm.advancedOptionsToggle/,
      }),
    );
    const format = screen.getByDisplayValue("codexConfig.upstreamFormatChat");
    await user.selectOptions(format, "anthropic");
    expect(props.onApiFormatChange).toHaveBeenCalledWith("anthropic");
  });

  it("hides advanced options for official providers", () => {
    renderFields({ category: "official" });
    expect(
      screen.queryByRole("button", {
        name: /providerForm.advancedOptionsToggle/,
      }),
    ).not.toBeInTheDocument();
  });

  it("shows Anthropic upstream options expanded", async () => {
    const user = userEvent.setup();
    const props = renderFields({ apiFormat: "anthropic" });

    const tokens = screen.getByLabelText("codexConfig.maxOutputTokensLabel");
    fireEvent.change(tokens, { target: { value: "8192" } });
    expect(props.onMaxOutputTokensChange).toHaveBeenCalledWith("8192");

    await user.click(
      screen.getByRole("switch", {
        name: "codexConfig.impersonateClaudeCodeLabel",
      }),
    );
    expect(props.onImpersonateClaudeCodeChange).toHaveBeenCalledWith(true);

    await user.selectOptions(
      screen.getByDisplayValue("codexConfig.anthropicAuthFieldAuthToken"),
      "ANTHROPIC_API_KEY",
    );
    expect(props.onAnthropicAuthFieldChange).toHaveBeenCalledWith(
      "ANTHROPIC_API_KEY",
    );
  });

  it("toggles chat reasoning capabilities", async () => {
    const user = userEvent.setup();
    const onCodexChatReasoningChange = vi.fn();
    renderFields({
      codexChatReasoning: { supportsThinking: true },
      onCodexChatReasoningChange,
    });

    await user.click(
      screen.getByRole("switch", { name: "codexConfig.reasoningEffortToggle" }),
    );
    expect(onCodexChatReasoningChange).toHaveBeenLastCalledWith({
      supportsThinking: true,
      supportsEffort: true,
      effortParam: "reasoning_effort",
    });

    await user.click(
      screen.getByRole("switch", { name: "codexConfig.reasoningModeToggle" }),
    );
    expect(onCodexChatReasoningChange).toHaveBeenLastCalledWith({
      supportsThinking: false,
      supportsEffort: false,
    });
  });

  it("edits the model mapping catalog and adds the default model to it", async () => {
    const user = userEvent.setup();
    const onCatalogModelsChange = vi.fn();
    const Harness = () => {
      const [models, setModels] = useState<CodexCatalogModel[]>([
        { model: "gpt-5", displayName: "GPT-5", contextWindow: "" },
      ]);
      return (
        <FormShell>
          <CodexFormFields
            {...baseProps({
              apiFormat: "openai_responses",
              codexModel: "gpt-5-mini",
            })}
            catalogModels={models}
            onCatalogModelsChange={(next) => {
              onCatalogModelsChange(next);
              setModels(next);
            }}
          />
        </FormShell>
      );
    };
    render(<Harness />);

    expect(
      screen.getByText("codexConfig.defaultModelNotInCatalog"),
    ).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "codexConfig.addToModelMapping" }),
    );
    await waitFor(() =>
      expect(onCatalogModelsChange).toHaveBeenLastCalledWith([
        { model: "gpt-5", displayName: "GPT-5", contextWindow: "" },
        { model: "gpt-5-mini", displayName: "gpt-5-mini", contextWindow: "" },
      ]),
    );

    const deleteButtons = screen.getAllByRole("button", {
      name: "common.delete",
    });
    await user.click(deleteButtons[0]);
    await waitFor(() =>
      expect(onCatalogModelsChange).toHaveBeenLastCalledWith([
        { model: "gpt-5-mini", displayName: "gpt-5-mini", contextWindow: "" },
      ]),
    );
  });

  it("fetches models with the configured user agent", async () => {
    modelFetch.fetchModelsForConfig.mockResolvedValue([{ id: "gpt-5" }]);
    renderFields({ customUserAgent: "my-agent/1.0", isFullUrl: true });

    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );

    await waitFor(() =>
      expect(modelFetch.fetchModelsForConfig).toHaveBeenCalledWith(
        "https://relay.example/v1",
        "sk-codex",
        true,
        undefined,
        "my-agent/1.0",
      ),
    );
  });

  it("reports missing credentials instead of fetching", () => {
    renderFields({ codexApiKey: "" });
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    expect(modelFetch.fetchModelsForConfig).not.toHaveBeenCalled();
    expect(modelFetch.showFetchModelsError).toHaveBeenCalledWith(
      null,
      expect.any(Function),
      { hasApiKey: false, hasBaseUrl: true },
    );
  });
});
