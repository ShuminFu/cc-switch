import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ClaudeFormFields } from "@/components/providers/forms/ClaudeFormFields";
import { Form } from "@/components/ui/form";
import type {
  ClaudeFormMeta,
  ProviderFormState,
} from "@/components/providers/forms/adapters/formSchema";

const copilotApiMock = vi.hoisted(() => ({
  copilotGetModels: vi.fn(),
  copilotGetModelsForAccount: vi.fn(),
}));

const modelFetchApiMock = vi.hoisted(() => ({
  fetchCodexOauthModels: vi.fn(),
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

vi.mock("@/lib/api/copilot", () => ({
  copilotGetModels: copilotApiMock.copilotGetModels,
  copilotGetModelsForAccount: copilotApiMock.copilotGetModelsForAccount,
}));

vi.mock("@/lib/api/model-fetch", () => ({
  fetchCodexOauthModels: modelFetchApiMock.fetchCodexOauthModels,
  fetchModelsForConfig: modelFetchApiMock.fetchModelsForConfig,
  showFetchModelsError: modelFetchApiMock.showFetchModelsError,
}));

vi.mock("@/components/providers/forms/CopilotAuthSection", () => ({
  CopilotAuthSection: () => <div data-testid="copilot-auth-section" />,
}));

vi.mock("@/components/providers/forms/CodexOAuthSection", () => ({
  CodexOAuthSection: () => <div data-testid="codex-oauth-section" />,
}));

type ClaudeFormFieldsProps = ComponentProps<typeof ClaudeFormFields>;

type ClaudeMetaOverrides = Partial<ClaudeFormMeta>;

/** REF-11: ClaudeFormFields reads its meta values from the form context. */
const FormShell = ({
  children,
  claude,
}: PropsWithChildren<{ claude: ClaudeMetaOverrides }>) => {
  const form = useForm<ProviderFormState>({
    defaultValues: {
      name: "",
      settingsConfig: "{}",
      formMeta: {
        endpointAutoSelect: false,
        pricing: { enabled: false, pricingModelSource: "inherit" },
        proxy: {
          isFullUrl: false,
          customUserAgent: "",
          headersOverride: "",
          bodyOverride: "",
        },
        claude: {
          apiFormat: "anthropic",
          apiKeyField: "ANTHROPIC_AUTH_TOKEN",
          githubAccountId: "gh-1",
          codexAccountId: null,
          codexFastMode: false,
          ...claude,
        },
      },
    },
  });

  return <Form {...form}>{children}</Form>;
};

const renderCopilotForm = (
  overrides: Partial<ClaudeFormFieldsProps> = {},
  claude: ClaudeMetaOverrides = {},
) => {
  const props: ClaudeFormFieldsProps = {
    shouldShowApiKey: false,
    apiKey: "",
    onApiKeyChange: vi.fn(),
    category: "official",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    isCopilotPreset: true,
    usesOAuth: true,
    isCopilotAuthenticated: true,
    isCodexOauthPreset: false,
    isCodexOauthAuthenticated: false,
    templateValueEntries: [],
    templateValues: {},
    templatePresetName: "",
    onTemplateValueChange: vi.fn(),
    shouldShowSpeedTest: false,
    baseUrl: "",
    onBaseUrlChange: vi.fn(),
    isEndpointModalOpen: false,
    onEndpointModalToggle: vi.fn(),
    onCustomEndpointsChange: vi.fn(),
    showEndpointTools: true,
    shouldShowModelSelector: true,
    claudeModel: "",
    defaultHaikuModel: "",
    defaultHaikuModelName: "",
    defaultSonnetModel: "claude-sonnet",
    defaultSonnetModelName: "Claude Sonnet",
    defaultOpusModel: "",
    defaultOpusModelName: "",
    defaultFableModel: "",
    defaultFableModelName: "",
    subagentModel: "",
    onModelChange: vi.fn(),
    speedTestEndpoints: [],
    onApiKeyFieldChange: vi.fn(),
    ...overrides,
  };

  return render(
    <FormShell claude={claude}>
      <ClaudeFormFields {...props} />
    </FormShell>,
  );
};

const renderCodexOauthForm = (overrides: Partial<ClaudeFormFieldsProps> = {}) =>
  renderCopilotForm(
    {
      isCopilotPreset: false,
      isCopilotAuthenticated: false,
      isCodexOauthPreset: true,
      isCodexOauthAuthenticated: true,
      ...overrides,
    },
    { githubAccountId: null, codexAccountId: "chatgpt-1" },
  );

describe("ClaudeFormFields", () => {
  beforeEach(() => {
    copilotApiMock.copilotGetModels.mockResolvedValue([]);
    copilotApiMock.copilotGetModelsForAccount.mockResolvedValue([]);
    modelFetchApiMock.fetchCodexOauthModels.mockResolvedValue([]);
    modelFetchApiMock.fetchModelsForConfig.mockResolvedValue([]);
  });

  it("不会在 Copilot 表单打开时自动获取模型列表", () => {
    renderCopilotForm();

    expect(copilotApiMock.copilotGetModels).not.toHaveBeenCalled();
    expect(copilotApiMock.copilotGetModelsForAccount).not.toHaveBeenCalled();
  });

  it("点击获取模型列表后才请求当前 Copilot 账号的模型", async () => {
    renderCopilotForm();

    fireEvent.click(
      screen.getByRole("button", {
        name: "providerForm.fetchModels",
      }),
    );

    await waitFor(() => {
      expect(copilotApiMock.copilotGetModelsForAccount).toHaveBeenCalledWith(
        "gh-1",
      );
    });
    expect(copilotApiMock.copilotGetModels).not.toHaveBeenCalled();
  });

  it("不会在 Codex OAuth 表单打开时自动获取模型列表", () => {
    renderCodexOauthForm();

    expect(modelFetchApiMock.fetchCodexOauthModels).not.toHaveBeenCalled();
  });

  it("点击获取模型列表后才请求当前 Codex OAuth 账号的模型", async () => {
    renderCodexOauthForm();

    fireEvent.click(
      screen.getByRole("button", {
        name: "providerForm.fetchModels",
      }),
    );

    await waitFor(() => {
      expect(modelFetchApiMock.fetchCodexOauthModels).toHaveBeenCalledWith(
        "chatgpt-1",
      );
    });
  });

  it("一键设置会同时写入 Subagent 模型", () => {
    const onModelChange = vi.fn();
    renderCopilotForm({
      claudeModel: "shared-model[1M]",
      defaultSonnetModel: "",
      defaultSonnetModelName: "",
      onModelChange,
    });

    fireEvent.click(
      screen.getByRole("button", {
        name: "providerForm.quickSetModels",
      }),
    );

    expect(onModelChange).toHaveBeenCalledWith(
      "CLAUDE_CODE_SUBAGENT_MODEL",
      "shared-model[1M]",
    );
  });

  // REF-26: fetch feedback and per-role model editing pinned before the
  // split into a state hook and presentational parts.
  describe("model fetching feedback", () => {
    beforeEach(() => {
      Object.values(toastMock).forEach((fn) => fn.mockReset());
    });

    const clickFetch = () =>
      fireEvent.click(
        screen.getByRole("button", { name: "providerForm.fetchModels" }),
      );

    it("asks to log in before fetching Copilot models", () => {
      renderCopilotForm({ isCopilotAuthenticated: false });
      clickFetch();
      expect(toastMock.error).toHaveBeenCalledWith("copilot.loginRequired");
      expect(copilotApiMock.copilotGetModelsForAccount).not.toHaveBeenCalled();
    });

    it("reports an empty and a failed Copilot model list", async () => {
      renderCopilotForm();
      clickFetch();
      await waitFor(() =>
        expect(toastMock.info).toHaveBeenCalledWith(
          "providerForm.fetchModelsEmpty",
        ),
      );

      vi.spyOn(console, "warn").mockImplementation(() => {});
      copilotApiMock.copilotGetModelsForAccount.mockRejectedValueOnce(
        new Error("offline"),
      );
      clickFetch();
      await waitFor(() =>
        expect(toastMock.error).toHaveBeenCalledWith(
          "copilot.loadModelsFailed",
        ),
      );
    });

    it("offers fetched Copilot models grouped by vendor", async () => {
      copilotApiMock.copilotGetModelsForAccount.mockResolvedValue([
        { id: "gpt-5.5", name: "GPT", vendor: "OpenAI" },
        { id: "claude-sonnet-4", name: "Sonnet", vendor: "Anthropic" },
      ]);
      renderCopilotForm();
      clickFetch();
      await waitFor(() =>
        expect(toastMock.success).toHaveBeenCalledWith(
          "providerForm.fetchModelsSuccess",
        ),
      );
      expect(
        screen.getAllByRole("button", { name: "a11y.selectModel" }).length,
      ).toBeGreaterThan(0);
    });

    it("asks to log in before fetching Codex OAuth models and reports errors", async () => {
      const { unmount } = renderCodexOauthForm({
        isCodexOauthAuthenticated: false,
      });
      clickFetch();
      expect(toastMock.error).toHaveBeenCalledWith("codexOauth.loginRequired");
      unmount();

      vi.spyOn(console, "warn").mockImplementation(() => {});
      modelFetchApiMock.fetchCodexOauthModels.mockRejectedValueOnce("nope");
      renderCodexOauthForm();
      clickFetch();
      await waitFor(() =>
        expect(modelFetchApiMock.showFetchModelsError).toHaveBeenCalled(),
      );
    });
  });

  describe("per-role models", () => {
    const renderCustom = (overrides: Partial<ClaudeFormFieldsProps> = {}) =>
      renderCopilotForm({
        isCopilotPreset: false,
        usesOAuth: false,
        isCopilotAuthenticated: false,
        category: "custom",
        ...overrides,
      });

    it("keeps the display name in sync while it mirrors the model", () => {
      const onModelChange = vi.fn();
      renderCustom({
        defaultSonnetModel: "sonnet-a",
        defaultSonnetModelName: "sonnet-a",
        onModelChange,
      });
      fireEvent.change(document.getElementById("claudeDefaultSonnetModel")!, {
        target: { value: "sonnet-b" },
      });
      expect(onModelChange).toHaveBeenCalledWith(
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "sonnet-b",
      );
      expect(onModelChange).toHaveBeenCalledWith(
        "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
        "sonnet-b",
      );
    });

    it("leaves a custom display name alone", () => {
      const onModelChange = vi.fn();
      renderCustom({
        defaultSonnetModel: "sonnet-a",
        defaultSonnetModelName: "My Sonnet",
        onModelChange,
      });
      fireEvent.change(document.getElementById("claudeDefaultSonnetModel")!, {
        target: { value: "sonnet-b" },
      });
      expect(onModelChange).toHaveBeenCalledTimes(1);
    });

    it("toggles the 1M context marker on a role", () => {
      const onModelChange = vi.fn();
      renderCustom({
        defaultSonnetModel: "sonnet-a",
        defaultSonnetModelName: "",
        onModelChange,
      });
      fireEvent.click(screen.getAllByRole("checkbox")[0]);
      expect(onModelChange).toHaveBeenCalledWith(
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "sonnet-a[1M]",
      );
    });
  });
});
