import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ClaudeFormFields } from "@/components/providers/forms/ClaudeFormFields";
import { GeminiFormFields } from "@/components/providers/forms/GeminiFormFields";
import { Form } from "@/components/ui/form";
import type { FetchedModel } from "@/lib/api/model-fetch";

/**
 * CCS-245: the Claude and Gemini forms drop a model list (and its toast) that
 * belongs to the previous API key.
 */

const fetchModelsForConfigMock = vi.hoisted(() => vi.fn());
const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  info: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api/model-fetch")>()),
  fetchModelsForConfig: (...args: unknown[]) =>
    fetchModelsForConfigMock(...args),
}));

vi.mock("sonner", () => ({ toast: toastMock }));

// Show the fetched model ids as plain text.
vi.mock("@/components/providers/forms/shared", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("@/components/providers/forms/shared")
  >()),
  ModelInputWithFetch: ({
    fetchedModels,
  }: {
    fetchedModels: FetchedModel[];
  }) => (
    <ul data-testid="fetched-models">
      {fetchedModels.map((model) => (
        <li key={model.id}>{model.id}</li>
      ))}
    </ul>
  ),
}));

vi.mock("@/components/providers/forms/CopilotAuthSection", () => ({
  CopilotAuthSection: () => null,
}));

vi.mock("@/components/providers/forms/CodexOAuthSection", () => ({
  CodexOAuthSection: () => null,
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

const models = (...ids: string[]): FetchedModel[] =>
  ids.map((id) => ({ id, ownedBy: null }));

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

type GeminiProps = ComponentProps<typeof GeminiFormFields>;
const geminiProps = (apiKey: string): GeminiProps => ({
  shouldShowApiKey: false,
  apiKey,
  onApiKeyChange: vi.fn(),
  shouldShowApiKeyLink: false,
  websiteUrl: "",
  shouldShowSpeedTest: false,
  baseUrl: "https://gemini.example.com",
  onBaseUrlChange: vi.fn(),
  isEndpointModalOpen: false,
  onEndpointModalToggle: vi.fn(),
  onCustomEndpointsChange: vi.fn(),
  autoSelect: false,
  onAutoSelectChange: vi.fn(),
  shouldShowModelField: true,
  model: "",
  onModelChange: vi.fn(),
  speedTestEndpoints: [],
});

type ClaudeProps = ComponentProps<typeof ClaudeFormFields>;
const claudeProps = (apiKey: string): ClaudeProps => ({
  shouldShowApiKey: false,
  apiKey,
  onApiKeyChange: vi.fn(),
  category: "third_party",
  shouldShowApiKeyLink: false,
  websiteUrl: "",
  isCopilotPreset: false,
  usesOAuth: false,
  isCopilotAuthenticated: false,
  selectedGitHubAccountId: null,
  onGitHubAccountSelect: vi.fn(),
  isCodexOauthPreset: false,
  isCodexOauthAuthenticated: false,
  selectedCodexAccountId: null,
  onCodexAccountSelect: vi.fn(),
  codexFastMode: false,
  onCodexFastModeChange: vi.fn(),
  templateValueEntries: [],
  templateValues: {},
  templatePresetName: "",
  onTemplateValueChange: vi.fn(),
  shouldShowSpeedTest: false,
  baseUrl: "https://claude.example.com",
  onBaseUrlChange: vi.fn(),
  isEndpointModalOpen: false,
  onEndpointModalToggle: vi.fn(),
  onCustomEndpointsChange: vi.fn(),
  autoSelect: false,
  onAutoSelectChange: vi.fn(),
  showEndpointTools: true,
  shouldShowModelSelector: true,
  claudeModel: "",
  defaultHaikuModel: "",
  defaultHaikuModelName: "",
  // A model value expands the section that holds the fetch button.
  defaultSonnetModel: "claude-sonnet",
  defaultSonnetModelName: "Claude Sonnet",
  defaultOpusModel: "",
  defaultOpusModelName: "",
  defaultFableModel: "",
  defaultFableModelName: "",
  subagentModel: "",
  onModelChange: vi.fn(),
  speedTestEndpoints: [],
  apiFormat: "anthropic",
  onApiFormatChange: vi.fn(),
  apiKeyField: "ANTHROPIC_AUTH_TOKEN",
  onApiKeyFieldChange: vi.fn(),
  isFullUrl: false,
  onFullUrlChange: vi.fn(),
  customUserAgent: "",
  onCustomUserAgentChange: vi.fn(),
  localProxyHeadersOverride: "",
  onLocalProxyHeadersOverrideChange: vi.fn(),
  localProxyBodyOverride: "",
  onLocalProxyBodyOverrideChange: vi.fn(),
});

const shownModels = () =>
  screen
    .getAllByTestId("fetched-models")
    .flatMap((list) =>
      Array.from(list.querySelectorAll("li")).map((li) => li.textContent),
    );

const flush = () => act(async () => {});

beforeEach(() => {
  fetchModelsForConfigMock.mockReset();
});

describe("model fetch follows the current API key (CCS-245)", () => {
  it.each([
    [
      "Gemini",
      (apiKey: string) => (
        <FormShell>
          <GeminiFormFields {...geminiProps(apiKey)} />
        </FormShell>
      ),
    ],
    [
      "Claude",
      (apiKey: string) => (
        <FormShell>
          <ClaudeFormFields {...claudeProps(apiKey)} />
        </FormShell>
      ),
    ],
  ])(
    "%s ignores the old key's response and clears on key change",
    async (_name, ui) => {
      const stale = deferred<FetchedModel[]>();
      fetchModelsForConfigMock
        .mockReturnValueOnce(stale.promise)
        .mockResolvedValueOnce(models("new-model"));
      const { rerender } = render(ui("sk-a"));

      fireEvent.click(
        screen.getByRole("button", { name: /providerForm\.fetchModels/ }),
      );
      rerender(ui("sk-b"));
      stale.resolve(models("old-model"));
      await flush();

      expect(shownModels()).not.toContain("old-model");
      expect(toastMock.success).not.toHaveBeenCalled();

      fireEvent.click(
        screen.getByRole("button", { name: /providerForm\.fetchModels/ }),
      );
      await flush();
      expect(fetchModelsForConfigMock.mock.lastCall?.[1]).toBe("sk-b");
      expect(shownModels()).toContain("new-model");

      rerender(ui("sk-c"));
      expect(shownModels()).not.toContain("new-model");
    },
  );
});
