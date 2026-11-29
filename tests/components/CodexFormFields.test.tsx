import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CodexFormFields } from "@/components/providers/forms/CodexFormFields";
import { Form } from "@/components/ui/form";
import { createTestQueryClient } from "../utils/testQueryClient";

const modelFetchMock = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
vi.mock("@/lib/api/model-fetch", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/model-fetch")>()),
  ...modelFetchMock,
}));

type Props = ComponentProps<typeof CodexFormFields>;

const Shell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return (
    <QueryClientProvider client={createTestQueryClient()}>
      <Form {...form}>{children}</Form>
    </QueryClientProvider>
  );
};

function renderCodex(overrides: Partial<Props> = {}) {
  const props: Props = {
    providerId: "p",
    codexApiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "custom",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    shouldShowSpeedTest: true,
    codexBaseUrl: "https://relay.example.com/v1",
    onBaseUrlChange: vi.fn(),
    isFullUrl: false,
    onFullUrlChange: vi.fn(),
    isEndpointModalOpen: false,
    onEndpointModalToggle: vi.fn(),
    autoSelect: true,
    onAutoSelectChange: vi.fn(),
    codexModel: "",
    onModelChange: vi.fn(),
    apiFormat: "openai_responses",
    onApiFormatChange: vi.fn(),
    anthropicAuthField: "ANTHROPIC_AUTH_TOKEN",
    onAnthropicAuthFieldChange: vi.fn(),
    impersonateClaudeCode: false,
    onImpersonateClaudeCodeChange: vi.fn(),
    maxOutputTokens: "",
    onMaxOutputTokensChange: vi.fn(),
    codexChatReasoning: {},
    onCodexChatReasoningChange: vi.fn(),
    promptCacheRouting: "auto",
    onPromptCacheRoutingChange: vi.fn(),
    catalogModels: [],
    onCatalogModelsChange: vi.fn(),
    speedTestEndpoints: [],
    customUserAgent: "",
    onCustomUserAgentChange: vi.fn(),
    localProxyHeadersOverride: "",
    onLocalProxyHeadersOverrideChange: vi.fn(),
    localProxyBodyOverride: "",
    onLocalProxyBodyOverrideChange: vi.fn(),
    ...overrides,
  };
  const view = render(
    <Shell>
      <CodexFormFields {...props} />
    </Shell>,
  );
  return { props, ...view };
}

beforeEach(() => {
  modelFetchMock.fetchModelsForConfig.mockReset();
  modelFetchMock.showFetchModelsError.mockReset();
});

describe("CodexFormFields upstream format", () => {
  it("shows the Anthropic-only options for the Anthropic format", () => {
    const { props } = renderCodex({ apiFormat: "anthropic" });

    expect(
      document.getElementById("codex-anthropic-auth-field"),
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("switch", {
        name: "codexConfig.impersonateClaudeCodeLabel",
      }),
    );
    expect(props.onImpersonateClaudeCodeChange).toHaveBeenCalledWith(true);

    fireEvent.change(
      document.getElementById("codex-anthropic-max-output-tokens")!,
      { target: { value: "16000" } },
    );
    expect(props.onMaxOutputTokensChange).toHaveBeenCalledWith("16000");
  });

  it("hides the Anthropic and reasoning options for native Responses", () => {
    renderCodex({ apiFormat: "openai_responses" });
    expect(
      document.getElementById("codex-anthropic-auth-field"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("switch", {
        name: "codexConfig.reasoningModeToggle",
      }),
    ).not.toBeInTheDocument();
  });

  it("hides the advanced section for official providers", () => {
    renderCodex({ category: "official" });
    expect(
      screen.queryByText("providerForm.advancedOptionsToggle"),
    ).not.toBeInTheDocument();
  });
});

describe("CodexFormFields chat reasoning", () => {
  it("starts collapsed for a plain chat provider", () => {
    renderCodex({ apiFormat: "openai_chat" });
    expect(
      screen.queryByRole("switch", {
        name: "codexConfig.reasoningModeToggle",
      }),
    ).not.toBeInTheDocument();
  });

  it("enables thinking without effort", () => {
    const { props } = renderCodex({ apiFormat: "openai_chat" });
    fireEvent.click(screen.getByText("providerForm.advancedOptionsToggle"));
    fireEvent.click(
      screen.getByRole("switch", { name: "codexConfig.reasoningModeToggle" }),
    );
    expect(props.onCodexChatReasoningChange).toHaveBeenCalledWith({
      supportsThinking: true,
      supportsEffort: undefined,
    });
  });

  it("enabling effort also enables thinking and picks the default param", () => {
    const { props } = renderCodex({ apiFormat: "openai_chat" });
    fireEvent.click(screen.getByText("providerForm.advancedOptionsToggle"));
    fireEvent.click(
      screen.getByRole("switch", {
        name: "codexConfig.reasoningEffortToggle",
      }),
    );
    expect(props.onCodexChatReasoningChange).toHaveBeenCalledWith({
      supportsThinking: true,
      supportsEffort: true,
      effortParam: "reasoning_effort",
    });
  });

  it("disabling thinking also disables effort", () => {
    const { props } = renderCodex({
      apiFormat: "openai_chat",
      codexChatReasoning: { supportsThinking: true, supportsEffort: true },
    });
    fireEvent.click(
      screen.getByRole("switch", { name: "codexConfig.reasoningModeToggle" }),
    );
    expect(props.onCodexChatReasoningChange).toHaveBeenCalledWith({
      supportsThinking: false,
      supportsEffort: false,
    });
  });
});

describe("CodexFormFields model mapping", () => {
  it("adds an empty mapping row", async () => {
    const { props } = renderCodex();
    fireEvent.click(screen.getByText("codexConfig.addCatalogModel"));
    await waitFor(() =>
      expect(props.onCatalogModelsChange).toHaveBeenLastCalledWith([
        { model: "", displayName: "", contextWindow: "" },
      ]),
    );
  });

  it("edits and removes existing rows without exposing row ids", async () => {
    const { props } = renderCodex({
      catalogModels: [
        { model: "deepseek-v4", displayName: "DeepSeek" },
        { model: "kimi-k2", displayName: "Kimi" },
      ],
    });

    fireEvent.change(screen.getByDisplayValue("Kimi"), {
      target: { value: "Kimi K2" },
    });
    await waitFor(() =>
      expect(props.onCatalogModelsChange).toHaveBeenLastCalledWith([
        { model: "deepseek-v4", displayName: "DeepSeek", contextWindow: "" },
        { model: "kimi-k2", displayName: "Kimi K2", contextWindow: "" },
      ]),
    );

    fireEvent.click(screen.getAllByTitle("common.delete")[0]);
    await waitFor(() =>
      expect(props.onCatalogModelsChange).toHaveBeenLastCalledWith([
        { model: "kimi-k2", displayName: "Kimi K2", contextWindow: "" },
      ]),
    );
  });

  it("offers to add a default model that is missing from the mapping", async () => {
    const { props } = renderCodex({
      codexModel: "gpt-5.5",
      catalogModels: [{ model: "deepseek-v4" }],
    });

    expect(
      screen.getByText("codexConfig.defaultModelNotInCatalog"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("codexConfig.addToModelMapping"));

    await waitFor(() =>
      expect(props.onCatalogModelsChange).toHaveBeenLastCalledWith([
        { model: "deepseek-v4", displayName: "", contextWindow: "" },
        { model: "gpt-5.5", displayName: "gpt-5.5", contextWindow: "" },
      ]),
    );
  });

  it("asks for an endpoint and key before fetching models", () => {
    renderCodex({ codexApiKey: "" });
    fireEvent.click(screen.getAllByText("providerForm.fetchModels")[0]);
    expect(modelFetchMock.showFetchModelsError).toHaveBeenCalledWith(
      null,
      expect.any(Function),
      { hasApiKey: false, hasBaseUrl: true },
    );
  });

  it("fetches models with the full-URL flag and custom User-Agent", async () => {
    modelFetchMock.fetchModelsForConfig.mockResolvedValue([{ id: "m1" }]);
    renderCodex({ isFullUrl: true, customUserAgent: "ua/1" });
    fireEvent.click(screen.getAllByText("providerForm.fetchModels")[0]);
    await waitFor(() =>
      expect(modelFetchMock.fetchModelsForConfig).toHaveBeenCalledWith(
        "https://relay.example.com/v1",
        "sk-test",
        true,
        undefined,
        "ua/1",
      ),
    );
  });
});
