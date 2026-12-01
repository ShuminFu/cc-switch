/**
 * CodexFormFields (CCS-1211, CCS-1406): key and endpoint, default model,
 * model fetch, model mapping rows, upstream format and reasoning options.
 */
import { useState, type ComponentProps, type ReactNode } from "react";
import { useForm } from "react-hook-form";
import { Form } from "@/components/ui/form";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CodexFormFields } from "@/components/providers/forms/CodexFormFields";
import {
  withEffort,
  withThinking,
} from "@/components/providers/forms/codex/CodexReasoningSection";
import type { CodexCatalogModel } from "@/types";

const fetchModelsForConfig = vi.hoisted(() => vi.fn());
const showFetchModelsError = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/model-fetch", () => ({
  fetchModelsForConfig,
  showFetchModelsError,
}));
const toastSuccess = vi.hoisted(() => vi.fn());
const toastInfo = vi.hoisted(() => vi.fn());
vi.mock("sonner", () => ({
  toast: { success: toastSuccess, info: toastInfo, error: vi.fn() },
}));
vi.mock("@/components/providers/forms/EndpointSpeedTest", () => ({
  default: ({ onClose }: { onClose: () => void }) => (
    <button type="button" onClick={onClose}>
      speed-test-dialog
    </button>
  ),
}));

type Props = ComponentProps<typeof CodexFormFields>;

function FormShell({ children }: { children: ReactNode }) {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
}

const wrapper = FormShell;

function baseProps(overrides: Partial<Props> = {}): Props {
  return {
    codexApiKey: "sk-test",
    onApiKeyChange: vi.fn(),
    category: "third_party",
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
    apiFormat: "openai_chat",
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
}

/** Controlled catalog, like the Codex section. */
function CatalogHost(
  props: Partial<Props> & { onModels: (m: CodexCatalogModel[]) => void },
) {
  const [models, setModels] = useState<CodexCatalogModel[]>(
    props.catalogModels ?? [],
  );
  return (
    <CodexFormFields
      {...baseProps(props)}
      catalogModels={models}
      onCatalogModelsChange={(next) => {
        setModels(next);
        props.onModels(next);
      }}
    />
  );
}

const openAdvanced = () =>
  fireEvent.click(
    screen.getByRole("button", { name: "providerForm.advancedOptionsToggle" }),
  );

describe("CodexFormFields", () => {
  beforeEach(() => {
    fetchModelsForConfig.mockReset();
    showFetchModelsError.mockReset();
    toastSuccess.mockReset();
    toastInfo.mockReset();
  });

  it("renders key, endpoint and default model, and reports edits", () => {
    const props = baseProps();
    render(<CodexFormFields {...props} />, { wrapper });
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "sk-new" },
    });
    expect(props.onApiKeyChange).toHaveBeenCalledWith("sk-new");
    fireEvent.change(document.getElementById("codexBaseUrl")!, {
      target: { value: "https://other.example.com" },
    });
    expect(props.onBaseUrlChange).toHaveBeenCalledWith(
      "https://other.example.com",
    );
    fireEvent.change(document.getElementById("codexDefaultModel")!, {
      target: { value: "gpt-5" },
    });
    expect(props.onModelChange).toHaveBeenCalledWith("gpt-5");
  });

  it("hides the default model and advanced options for official providers", () => {
    render(<CodexFormFields {...baseProps({ category: "official" })} />, {
      wrapper,
    });
    expect(document.getElementById("codexDefaultModel")).toBeNull();
    expect(
      screen.queryByRole("button", {
        name: "providerForm.advancedOptionsToggle",
      }),
    ).toBeNull();
  });

  it("fetches models and offers them as default-model suggestions", async () => {
    fetchModelsForConfig.mockResolvedValue([
      { id: "gpt-5", ownedBy: "openai" },
      { id: "gpt-5-mini", ownedBy: "openai" },
    ]);
    const props = baseProps({ providerId: "p1", customUserAgent: "ua" });
    render(<CodexFormFields {...props} />, { wrapper });
    fireEvent.click(
      screen.getAllByRole("button", { name: "providerForm.fetchModels" })[0],
    );
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith(
        "providerForm.fetchModelsSuccess",
      ),
    );
    expect(fetchModelsForConfig).toHaveBeenCalledWith(
      "https://relay.example.com/v1",
      "sk-test",
      false,
      undefined,
      "ua",
      undefined,
      "p1",
    );
    expect(
      screen.getByRole("button", { name: "providerForm.chooseFetchedModel" }),
    ).toBeInTheDocument();
  });

  it("reports an empty model list and a missing key without fetching", async () => {
    fetchModelsForConfig.mockResolvedValue([]);
    const { rerender } = render(<CodexFormFields {...baseProps()} />, {
      wrapper,
    });
    fireEvent.click(
      screen.getAllByRole("button", { name: "providerForm.fetchModels" })[0],
    );
    await waitFor(() =>
      expect(toastInfo).toHaveBeenCalledWith("providerForm.fetchModelsEmpty"),
    );

    rerender(<CodexFormFields {...baseProps({ codexApiKey: "" })} />, {
      wrapper,
    });
    fireEvent.click(
      screen.getAllByRole("button", { name: "providerForm.fetchModels" })[0],
    );
    expect(showFetchModelsError).toHaveBeenCalledWith(null, expect.anything(), {
      hasApiKey: false,
      hasBaseUrl: true,
    });
    expect(fetchModelsForConfig).toHaveBeenCalledTimes(1);
  });

  it("drops a response that arrives after the key changed", async () => {
    let resolve: (models: unknown[]) => void = () => {};
    fetchModelsForConfig.mockReturnValue(
      new Promise((r) => {
        resolve = r;
      }),
    );
    const { rerender } = render(<CodexFormFields {...baseProps()} />, {
      wrapper,
    });
    fireEvent.click(
      screen.getAllByRole("button", { name: "providerForm.fetchModels" })[0],
    );
    rerender(<CodexFormFields {...baseProps({ codexApiKey: "sk-other" })} />, {
      wrapper,
    });
    await act(async () => resolve([{ id: "stale", ownedBy: "x" }]));
    expect(toastSuccess).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "providerForm.chooseFetchedModel" }),
    ).toBeNull();
  });

  it("adds, edits and removes model mapping rows", async () => {
    const onModels = vi.fn();
    render(<CatalogHost onModels={onModels} />, { wrapper });
    openAdvanced();
    fireEvent.click(
      screen.getByRole("button", { name: "codexConfig.addCatalogModel" }),
    );
    await waitFor(() => expect(onModels).toHaveBeenCalledTimes(1));
    expect(onModels.mock.calls[0][0]).toEqual([
      { model: "", displayName: "", contextWindow: "" },
    ]);

    fireEvent.change(screen.getByLabelText("codexConfig.catalogColumnModel"), {
      target: { value: "upstream-a" },
    });
    fireEvent.change(
      screen.getByLabelText("codexConfig.catalogColumnContext"),
      { target: { value: "128" } },
    );
    await waitFor(() =>
      expect(onModels.mock.calls.at(-1)?.[0]).toEqual([
        { model: "upstream-a", displayName: "", contextWindow: "128" },
      ]),
    );

    fireEvent.click(screen.getByTitle("common.delete"));
    await waitFor(() => expect(onModels.mock.calls.at(-1)?.[0]).toEqual([]));
  });

  it("keeps native-profile fields of catalog rows and offers to map the default model", async () => {
    const onModels = vi.fn();
    const props = baseProps({ codexModel: "gpt-x" });
    render(
      <CatalogHost
        {...props}
        onModels={onModels}
        catalogModels={[
          {
            model: "gpt-5",
            displayName: "GPT 5",
            contextWindow: "400000",
            supportsParallelToolCalls: true,
            baseInstructions: "be brief",
            inputModalities: ["text"],
          },
        ]}
      />,
      { wrapper },
    );
    // A mapping exists, so the advanced section opened by itself.
    expect(screen.getByDisplayValue("GPT 5")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "codexConfig.addToModelMapping" }),
    );
    await waitFor(() => expect(onModels).toHaveBeenCalled());
    expect(onModels.mock.calls.at(-1)?.[0]).toEqual([
      {
        model: "gpt-5",
        displayName: "GPT 5",
        contextWindow: "400000",
        supportsParallelToolCalls: true,
        baseInstructions: "be brief",
        inputModalities: ["text"],
      },
      { model: "gpt-x", displayName: "gpt-x", contextWindow: "" },
    ]);
  });

  it("shows the Anthropic upstream options and filters the output ceiling", () => {
    const props = baseProps({ apiFormat: "anthropic" });
    render(<CodexFormFields {...props} />, { wrapper });
    // An Anthropic upstream opens the advanced section.
    fireEvent.click(
      screen.getByRole("switch", {
        name: "codexConfig.impersonateClaudeCodeLabel",
      }),
    );
    expect(props.onImpersonateClaudeCodeChange).toHaveBeenCalledWith(true);
    fireEvent.change(
      document.getElementById("codex-anthropic-max-output-tokens")!,
      { target: { value: "8192" } },
    );
    expect(props.onMaxOutputTokensChange).toHaveBeenCalledWith("8192");
    // Reasoning options belong to the Chat conversion only.
    expect(
      screen.queryByRole("switch", { name: "codexConfig.reasoningModeToggle" }),
    ).toBeNull();
  });

  it("toggles reasoning support for a Chat upstream", () => {
    const props = baseProps({
      codexChatReasoning: { supportsThinking: true },
    });
    render(<CodexFormFields {...props} />, { wrapper });
    fireEvent.click(
      screen.getByRole("switch", { name: "codexConfig.reasoningEffortToggle" }),
    );
    expect(props.onCodexChatReasoningChange).toHaveBeenCalledWith({
      supportsThinking: true,
      supportsEffort: true,
      effortParam: "reasoning_effort",
    });
    fireEvent.click(
      screen.getByRole("switch", { name: "codexConfig.reasoningModeToggle" }),
    );
    expect(props.onCodexChatReasoningChange).toHaveBeenLastCalledWith({
      supportsThinking: false,
      supportsEffort: false,
    });
  });

  it("derives reasoning flags consistently", () => {
    expect(withThinking({ supportsEffort: true }, false)).toEqual({
      supportsThinking: false,
      supportsEffort: false,
    });
    expect(withEffort({ effortParam: "effort" }, true)).toEqual({
      supportsThinking: true,
      supportsEffort: true,
      effortParam: "effort",
    });
    expect(withEffort({ supportsThinking: true }, false)).toEqual({
      supportsThinking: true,
      supportsEffort: false,
      effortParam: "none",
    });
  });

  it("opens and closes the endpoint speed test", () => {
    const props = baseProps({ isEndpointModalOpen: true });
    render(<CodexFormFields {...props} />, { wrapper });
    fireEvent.click(screen.getByRole("button", { name: "speed-test-dialog" }));
    expect(props.onEndpointModalToggle).toHaveBeenCalledWith(false);
  });
});
