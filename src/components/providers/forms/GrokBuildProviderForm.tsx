import { useEffect, useMemo, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Form,
  FormControl,
  FormField,
  FormItem,
  FormLabel,
  FormMessage,
} from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import JsonEditor from "@/components/JsonEditor";
import { useDarkMode } from "@/hooks/useDarkMode";
import {
  createProviderSchema,
  type ProviderFormData,
} from "@/lib/schemas/provider";
import { formatRequestOverrideObject } from "@/lib/requestOverrides";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderCategory,
} from "@/types";
import type { ProviderFormProps, ProviderFormValues } from "./ProviderForm";
import { BasicFormFields } from "./BasicFormFields";
import { CodexFormFields } from "./CodexFormFields";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import {
  buildGrokBuildConfig,
  parseGrokBuildConfig,
  isGrokBuildConfigParseable,
  updateGrokBuildConfig,
  validateGrokBuildConfig,
} from "@/utils/grokBuildConfig";
import { resolveProviderIcon } from "@/utils/providerIcon";
import { formAdapters } from "./adapters";
import { grokApiBackendFromApiFormat } from "./adapters/grokbuild";

type GrokBuildProviderFormProps = Omit<ProviderFormProps, "appId">;

const grokPresetEntries = formAdapters.grokbuild.presetEntries();

export function GrokBuildProviderForm({
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onSubmittingChange,
  initialData,
  showButtons = true,
}: GrokBuildProviderFormProps) {
  const { t } = useTranslation();
  const providerSchema = useMemo(() => createProviderSchema(t), [t]);
  const isDarkMode = useDarkMode();
  const initialConfigText =
    typeof initialData?.settingsConfig?.config === "string"
      ? initialData.settingsConfig.config
      : undefined;
  const initialConfig = useMemo(
    () => parseGrokBuildConfig(initialConfigText, initialData?.name),
    [initialConfigText, initialData?.name],
  );

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [category, setCategory] = useState<ProviderCategory | undefined>(
    initialData?.category ?? "custom",
  );
  const [isPartner, setIsPartner] = useState(
    initialData?.meta?.isPartner ?? false,
  );
  const [partnerPromotionKey, setPartnerPromotionKey] = useState<string>();
  const [profile, setProfile] = useState(initialConfig.model);
  const [upstreamModel, setUpstreamModel] = useState(
    initialConfig.upstreamModel ?? initialConfig.model,
  );
  const [baseUrl, setBaseUrl] = useState(initialConfig.baseUrl);
  const [apiKey, setApiKey] = useState(initialConfig.apiKey);
  const [apiBackend, setApiBackend] = useState(initialConfig.apiBackend);
  const [contextWindow, setContextWindow] = useState(
    String(initialConfig.contextWindow),
  );
  const [rawConfig, setRawConfig] = useState(
    initialConfigText ?? buildGrokBuildConfig(initialConfig),
  );
  const [apiFormat, setApiFormat] = useState<CodexApiFormat>(
    (initialData?.meta?.apiFormat as CodexApiFormat | undefined) ??
      "openai_responses",
  );
  const [anthropicAuthField, setAnthropicAuthField] =
    useState<ClaudeApiKeyField>(
      initialData?.meta?.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN",
    );
  const [impersonateClaudeCode, setImpersonateClaudeCode] = useState(
    initialData?.meta?.impersonateClaudeCode === true,
  );
  const [maxOutputTokens, setMaxOutputTokens] = useState(
    initialData?.meta?.maxOutputTokens
      ? String(initialData.meta.maxOutputTokens)
      : "",
  );
  const [codexChatReasoning, setCodexChatReasoning] =
    useState<CodexChatReasoning>(initialData?.meta?.codexChatReasoning ?? {});
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(
      initialData?.meta?.promptCacheRouting ?? "auto",
    );
  const [isFullUrl, setIsFullUrl] = useState(
    initialData?.meta?.isFullUrl ?? false,
  );
  const [customUserAgent, setCustomUserAgent] = useState(
    initialData?.meta?.customUserAgent ?? "",
  );
  const [headersOverride, setHeadersOverride] = useState(
    formatRequestOverrideObject(
      initialData?.meta?.localProxyRequestOverrides?.headers,
    ),
  );
  const [bodyOverride, setBodyOverride] = useState(
    formatRequestOverrideObject(
      initialData?.meta?.localProxyRequestOverrides?.body,
    ),
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState(
    initialData?.meta?.endpointAutoSelect ?? true,
  );
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [presetEndpoints, setPresetEndpoints] = useState<string[]>([]);
  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    [],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues: {
      name: initialData?.name ?? initialConfig.name,
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: JSON.stringify({ config: rawConfig }),
      icon:
        resolveProviderIcon(
          "grokbuild",
          initialData?.icon,
          initialData?.iconColor,
        ) ?? "",
      iconColor: initialData?.iconColor ?? "",
    },
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;
  const websiteUrl = form.watch("websiteUrl") ?? "";

  useEffect(() => {
    onSubmittingChange?.(isSubmitting);
  }, [isSubmitting, onSubmittingChange]);

  const presetCategoryLabels = useMemo(
    () => ({
      official: t("providerForm.categoryOfficial"),
      cn_official: t("providerForm.categoryCnOfficial"),
      aggregator: t("providerForm.categoryAggregation"),
      third_party: t("providerForm.categoryThirdParty"),
    }),
    [t],
  );

  const speedTestEndpoints = useMemo(() => {
    const urls = new Set<string>();
    const add = (url?: string) => {
      const normalized = url?.trim().replace(/\/+$/, "");
      if (normalized) urls.add(normalized);
    };
    add(baseUrl);
    presetEndpoints.forEach(add);
    draftCustomEndpoints.forEach(add);
    return Array.from(urls).map((url) => ({ url }));
  }, [baseUrl, draftCustomEndpoints, presetEndpoints]);

  const syncStructuredConfig = (
    overrides: Partial<ReturnType<typeof parseGrokBuildConfig>>,
  ) => {
    const next = {
      model: profile,
      upstreamModel,
      baseUrl,
      name: form.getValues("name") || initialConfig.name,
      apiKey,
      apiBackend,
      contextWindow: Number.parseInt(contextWindow, 10),
      ...overrides,
    };
    // An unparseable raw config is never rewritten (CCS-1029).
    setRawConfig((current) =>
      isGrokBuildConfigParseable(current)
        ? updateGrokBuildConfig(current, next)
        : current,
    );
  };

  const handlePresetChange = (presetId: string) => {
    setSelectedPresetId(presetId);
    if (presetId === "custom") {
      setCategory("custom");
      setIsPartner(false);
      setPartnerPromotionKey(undefined);
      setPresetEndpoints([]);
      return;
    }

    const entry = grokPresetEntries.find(
      (candidate) => candidate.id === presetId,
    );
    if (!entry) return;
    const preset = entry.preset;
    const presetState = formAdapters.grokbuild.presetState(preset);
    const presetName = presetState.nameKey
      ? String(t(presetState.nameKey))
      : presetState.name;
    const presetBaseUrl = presetState.baseUrl;
    const presetModel = presetState.upstreamModel ?? profile;
    const presetApiFormat = presetState.apiFormat;
    const presetApiKey = presetState.apiKey;
    const presetApiBackend = presetState.apiBackend;

    form.setValue("name", presetName);
    form.setValue("websiteUrl", preset.websiteUrl ?? "");
    form.setValue("icon", preset.icon ?? "");
    form.setValue("iconColor", preset.iconColor ?? "");
    setCategory(preset.category ?? "custom");
    setIsPartner(preset.isPartner ?? false);
    setPartnerPromotionKey(preset.partnerPromotionKey);
    setBaseUrl(presetBaseUrl);
    setApiKey(presetApiKey);
    setUpstreamModel(presetModel);
    setApiFormat(presetApiFormat);
    setApiBackend(presetApiBackend);
    setPresetEndpoints(presetState.endpointCandidates);
    setRawConfig(
      buildGrokBuildConfig({
        model: profile,
        upstreamModel: presetModel,
        baseUrl: presetBaseUrl,
        name: presetName,
        apiKey: presetApiKey,
        apiBackend: presetApiBackend,
        contextWindow: Number.parseInt(contextWindow, 10),
      }),
    );
  };

  const handleRawConfigChange = (value: string) => {
    setRawConfig(value);
    if (validateGrokBuildConfig(value)) return;
    const parsed = parseGrokBuildConfig(value, form.getValues("name"));
    setProfile(parsed.model);
    setUpstreamModel(parsed.upstreamModel ?? parsed.model);
    setBaseUrl(parsed.baseUrl);
    setApiKey(parsed.apiKey);
    setApiBackend(parsed.apiBackend);
    setContextWindow(String(parsed.contextWindow));
    if (parsed.name) form.setValue("name", parsed.name);
  };

  const handleSubmit = async (values: ProviderFormData) => {
    const result = formAdapters.grokbuild.collectSubmitValues(
      {
        name: values.name,
        baseUrl,
        apiKey,
        profile,
        contextWindow,
        rawConfig,
        upstreamModel,
        apiBackend,
        apiFormat,
        anthropicAuthField,
        impersonateClaudeCode,
        maxOutputTokens,
        codexChatReasoning,
        promptCacheRouting,
        isFullUrl,
        endpointAutoSelect,
        isPartner,
        partnerPromotionKey,
        customUserAgent,
        headersOverride,
        bodyOverride,
        draftCustomEndpoints,
        isEdit: Boolean(providerId),
        initialMeta: initialData?.meta,
      },
      t,
    );
    if (result.blockingIssue) {
      toast.error(result.blockingIssue);
      return;
    }

    const payload: ProviderFormValues = {
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      notes: values.notes?.trim() ?? "",
      settingsConfig: result.settingsConfig ?? values.settingsConfig,
      presetId: selectedPresetId ?? undefined,
      presetCategory: category ?? "custom",
      isPartner,
      meta: result.meta,
    };

    await onSubmit(payload);
  };

  const rawConfigError = validateGrokBuildConfig(rawConfig);
  // While config.toml does not parse, the structured fields are locked so
  // typing in them cannot discard the hand-edited text.
  const structuredLocked = !isGrokBuildConfigParseable(rawConfig);

  return (
    <Form {...form}>
      <form
        id="provider-form"
        onSubmit={form.handleSubmit(handleSubmit)}
        className="space-y-6"
      >
        {!initialData && (
          <ProviderPresetSelector
            selectedPresetId={selectedPresetId}
            presetEntries={grokPresetEntries}
            presetCategoryLabels={presetCategoryLabels}
            onPresetChange={handlePresetChange}
            category={category}
          />
        )}

        <BasicFormFields form={form} />

        <fieldset
          disabled={structuredLocked}
          aria-describedby={
            structuredLocked ? "grokbuild-structured-locked" : undefined
          }
          className="m-0 min-w-0 space-y-6 border-0 p-0"
        >
          {structuredLocked && (
            <p
              id="grokbuild-structured-locked"
              role="status"
              className="text-xs text-destructive"
            >
              {t("grokBuild.fixRawConfigFirst")}
            </p>
          )}
          <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
            <FormItem>
              <FormLabel htmlFor="grokbuild-profile">
                {t("grokBuild.profile")}
              </FormLabel>
              <Input
                id="grokbuild-profile"
                value={profile}
                onChange={(event) => {
                  const value = event.target.value;
                  setProfile(value);
                  syncStructuredConfig({ model: value });
                }}
                placeholder="grok-4.5"
                autoComplete="off"
              />
            </FormItem>

            <FormItem>
              <FormLabel htmlFor="grokbuild-api-backend">
                {t("grokBuild.apiBackend")}
              </FormLabel>
              <Input
                id="grokbuild-api-backend"
                value={apiBackend}
                onChange={(event) => {
                  const value = event.target.value;
                  setApiBackend(value);
                  syncStructuredConfig({ apiBackend: value });
                }}
                placeholder="responses"
                autoComplete="off"
              />
            </FormItem>

            <FormItem>
              <FormLabel htmlFor="grokbuild-context-window">
                {t("grokBuild.contextWindow")}
              </FormLabel>
              <Input
                id="grokbuild-context-window"
                type="number"
                min={1}
                step={1}
                value={contextWindow}
                onChange={(event) => {
                  const value = event.target.value;
                  setContextWindow(value);
                  syncStructuredConfig({
                    contextWindow: Number.parseInt(value, 10),
                  });
                }}
              />
            </FormItem>
          </div>

          <CodexFormFields
            appId="grokbuild"
            providerId={providerId}
            codexApiKey={apiKey}
            onApiKeyChange={(value) => {
              setApiKey(value);
              syncStructuredConfig({ apiKey: value });
            }}
            category={category}
            shouldShowApiKeyLink={Boolean(websiteUrl)}
            websiteUrl={websiteUrl}
            isPartner={isPartner}
            partnerPromotionKey={partnerPromotionKey}
            shouldShowSpeedTest
            codexBaseUrl={baseUrl}
            onBaseUrlChange={(value) => {
              setBaseUrl(value);
              syncStructuredConfig({ baseUrl: value });
            }}
            isFullUrl={isFullUrl}
            onFullUrlChange={setIsFullUrl}
            isEndpointModalOpen={isEndpointModalOpen}
            onEndpointModalToggle={setIsEndpointModalOpen}
            onCustomEndpointsChange={setDraftCustomEndpoints}
            autoSelect={endpointAutoSelect}
            onAutoSelectChange={setEndpointAutoSelect}
            codexModel={upstreamModel}
            onModelChange={(value) => {
              setUpstreamModel(value);
              syncStructuredConfig({ upstreamModel: value });
            }}
            apiFormat={apiFormat}
            onApiFormatChange={(value) => {
              const backend = grokApiBackendFromApiFormat(value);
              setApiFormat(value);
              setApiBackend(backend);
              syncStructuredConfig({ apiBackend: backend });
            }}
            anthropicAuthField={anthropicAuthField}
            onAnthropicAuthFieldChange={setAnthropicAuthField}
            impersonateClaudeCode={impersonateClaudeCode}
            onImpersonateClaudeCodeChange={setImpersonateClaudeCode}
            maxOutputTokens={maxOutputTokens}
            onMaxOutputTokensChange={setMaxOutputTokens}
            codexChatReasoning={codexChatReasoning}
            onCodexChatReasoningChange={setCodexChatReasoning}
            promptCacheRouting={promptCacheRouting}
            onPromptCacheRoutingChange={setPromptCacheRouting}
            speedTestEndpoints={speedTestEndpoints}
            customUserAgent={customUserAgent}
            onCustomUserAgentChange={setCustomUserAgent}
            localProxyHeadersOverride={headersOverride}
            onLocalProxyHeadersOverrideChange={setHeadersOverride}
            localProxyBodyOverride={bodyOverride}
            onLocalProxyBodyOverrideChange={setBodyOverride}
          />
        </fieldset>

        <div className="space-y-2">
          <FormLabel htmlFor="grokbuild-config-toml">
            {t("grokBuild.rawConfig")}
          </FormLabel>
          <JsonEditor
            value={rawConfig}
            onChange={handleRawConfigChange}
            placeholder=""
            darkMode={isDarkMode}
            rows={12}
            showValidation={false}
            language="javascript"
          />
          {rawConfigError && (
            <p className="text-xs text-destructive">
              {t("grokBuild.invalidToml", {
                error: rawConfigError,
              })}
            </p>
          )}
        </div>

        <FormField
          control={form.control}
          name="settingsConfig"
          render={() => (
            <FormItem className="hidden">
              <FormControl>
                <Input type="hidden" />
              </FormControl>
              <FormMessage />
            </FormItem>
          )}
        />

        {showButtons && (
          <div className="flex justify-end gap-2">
            <Button variant="outline" type="button" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={isSubmitting}>
              {submitLabel}
            </Button>
          </div>
        )}
      </form>
    </Form>
  );
}
