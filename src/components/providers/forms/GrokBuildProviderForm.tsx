import { useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import {
  buildLocalProxyRequestOverrides,
  formatRequestOverrideObject,
} from "@/lib/requestOverrides";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import type { ProviderFormProps, ProviderFormValues } from "./ProviderForm";
import { BasicFormFields } from "./BasicFormFields";
import { CodexFormFields } from "./CodexFormFields";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import { codexApiFormatFromWireApi } from "@/utils/providerConfigUtils";
import {
  buildGrokBuildConfig,
  parseGrokBuildConfig,
  updateGrokBuildConfig,
  validateGrokBuildConfig,
} from "@/utils/grokBuildConfig";
import { inspectCodexToml } from "@/hooks/useCodexToml";
import { resolveProviderIcon } from "@/utils/providerIcon";
import { useRhfDirtyTracker } from "@/hooks/useFormDirtyTracker";

type GrokBuildProviderFormProps = Omit<ProviderFormProps, "appId">;

/**
 * How long field edits wait before they are written into the raw TOML shown
 * in the editor. Rebuilding the TOML (parse + stringify) and pushing it into
 * CodeMirror on every keystroke made typing lag; the fields themselves are
 * updated at once, and submit builds the TOML from them directly.
 */
export const GROK_BUILD_TOML_SYNC_DELAY_MS = 250;

const grokPresetEntries: Array<{
  id: string;
  preset: CodexProviderPreset;
}> = codexProviderPresets
  .map((preset, index) => ({ id: `grokbuild-${index}`, preset }))
  .filter(({ preset }) => preset.category !== "official" && !preset.isOfficial);

type ApplyGrokPreset = (
  preset: CodexProviderPreset,
  fields: Awaited<ReturnType<typeof inspectCodexToml>> | undefined,
) => void;

export const grokApiBackendFromApiFormat = (format: CodexApiFormat): string => {
  if (format === "openai_chat") return "chat_completions";
  if (format === "anthropic") return "messages";
  return "responses";
};

export function GrokBuildProviderForm({
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onSubmittingChange,
  onDirtyChange,
  initialData,
  showButtons = true,
}: GrokBuildProviderFormProps) {
  const { t } = useTranslation();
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

  const dirtyTrackerProps = useRhfDirtyTracker(form, onDirtyChange, {
    profile,
    upstreamModel,
    baseUrl,
    apiKey,
    apiBackend,
    contextWindow,
    rawConfig,
    apiFormat,
    impersonateClaudeCode,
    maxOutputTokens,
    isFullUrl,
    customUserAgent,
    headersOverride,
    bodyOverride,
    endpointAutoSelect,
    draftCustomEndpoints,
  });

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

  // Field edits mark the raw TOML as behind the fields; the effect below
  // writes them into it once typing pauses. Edits that come *from* the TOML
  // (the raw editor, a preset) clear the mark so they are not written back.
  const rawConfigBehindFieldsRef = useRef(false);
  const markRawConfigBehindFields = useCallback(() => {
    rawConfigBehindFieldsRef.current = true;
  }, []);

  useEffect(() => {
    if (!rawConfigBehindFieldsRef.current) return;
    // Every field change re-runs this effect and restarts the timer, so the
    // closure that fires always holds the latest field values.
    const timer = setTimeout(() => {
      rawConfigBehindFieldsRef.current = false;
      const next = {
        model: profile,
        upstreamModel,
        baseUrl,
        name: form.getValues("name") || initialConfig.name,
        apiKey,
        apiBackend,
        contextWindow: Number.parseInt(contextWindow, 10),
      };
      setRawConfig((current) => updateGrokBuildConfig(current, next));
    }, GROK_BUILD_TOML_SYNC_DELAY_MS);
    return () => clearTimeout(timer);
  }, [
    profile,
    upstreamModel,
    baseUrl,
    apiKey,
    apiBackend,
    contextWindow,
    form,
    initialConfig.name,
  ]);

  // REF-17: preset TOML fields are read by the backend; only the latest
  // selection may apply its (asynchronous) result.
  const latestPresetIdRef = useRef<string | null>(null);

  // Stable so the memoized preset grid does not re-render on every keystroke;
  // the latest applyPreset (and the field values it reads) comes via a ref.
  const applyPresetRef = useRef<ApplyGrokPreset>(() => {});
  const handlePresetChange = useCallback((presetId: string) => {
    latestPresetIdRef.current = presetId;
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
    void inspectCodexToml(entry.preset.config)
      .catch(() => undefined)
      .then((fields) => {
        if (latestPresetIdRef.current === presetId) {
          applyPresetRef.current(entry.preset, fields);
        }
      });
  }, []);

  const applyPreset: ApplyGrokPreset = (preset, fields) => {
    const presetName = preset.nameKey ? String(t(preset.nameKey)) : preset.name;
    const presetBaseUrl = fields?.baseUrl ?? "";
    const presetModel = fields?.model ?? profile;
    const presetApiFormat =
      preset.apiFormat ??
      codexApiFormatFromWireApi(fields?.wireApi) ??
      "openai_responses";
    const presetApiKey =
      "auth" in preset && typeof preset.auth?.OPENAI_API_KEY === "string"
        ? preset.auth.OPENAI_API_KEY
        : "";
    const presetApiBackend = grokApiBackendFromApiFormat(presetApiFormat);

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
    setPresetEndpoints(preset.endpointCandidates ?? []);
    rawConfigBehindFieldsRef.current = false;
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
  applyPresetRef.current = applyPreset;

  const handleRawConfigChange = useCallback(
    (value: string) => {
      setRawConfig(value);
      if (validateGrokBuildConfig(value)) return;
      // The user's TOML is now the source; a pending field sync must not
      // overwrite it.
      rawConfigBehindFieldsRef.current = false;
      const parsed = parseGrokBuildConfig(value, form.getValues("name"));
      setProfile(parsed.model);
      setUpstreamModel(parsed.upstreamModel ?? parsed.model);
      setBaseUrl(parsed.baseUrl);
      setApiKey(parsed.apiKey);
      setApiBackend(parsed.apiBackend);
      setContextWindow(String(parsed.contextWindow));
      if (parsed.name) form.setValue("name", parsed.name);
    },
    [form],
  );

  const handleApiKeyChange = useCallback(
    (value: string) => {
      setApiKey(value);
      markRawConfigBehindFields();
    },
    [markRawConfigBehindFields],
  );
  const handleBaseUrlChange = useCallback(
    (value: string) => {
      setBaseUrl(value);
      markRawConfigBehindFields();
    },
    [markRawConfigBehindFields],
  );
  const handleUpstreamModelChange = useCallback(
    (value: string) => {
      setUpstreamModel(value);
      markRawConfigBehindFields();
    },
    [markRawConfigBehindFields],
  );
  const handleApiFormatChange = useCallback(
    (value: CodexApiFormat) => {
      setApiFormat(value);
      setApiBackend(grokApiBackendFromApiFormat(value));
      markRawConfigBehindFields();
    },
    [markRawConfigBehindFields],
  );

  // Submit builds the TOML from the field values, never from the (possibly
  // not yet synced) editor text alone, so a fast "type then Add" keeps every
  // character.
  const handleSubmit = async (values: ProviderFormData) => {
    const name = values.name.trim();
    const parsedContextWindow = Number.parseInt(contextWindow, 10);
    const envKey = parseGrokBuildConfig(rawConfig).envKey?.trim();
    if (
      !name ||
      !baseUrl.trim() ||
      (!apiKey.trim() && !envKey) ||
      !profile.trim()
    ) {
      toast.error(t("providerForm.requiredFields"));
      return;
    }
    if (!Number.isInteger(parsedContextWindow) || parsedContextWindow <= 0) {
      toast.error(t("grokBuild.contextWindowInvalid"));
      return;
    }

    const finalConfig = updateGrokBuildConfig(rawConfig, {
      model: profile,
      upstreamModel,
      baseUrl,
      name,
      apiKey,
      apiBackend,
      contextWindow: parsedContextWindow,
    });
    const configError = validateGrokBuildConfig(finalConfig);
    if (configError) {
      toast.error(
        t("grokBuild.invalidToml", {
          error: configError,
        }),
      );
      return;
    }

    const requestOverrides = buildLocalProxyRequestOverrides(
      headersOverride,
      bodyOverride,
    );
    if (requestOverrides.error) {
      toast.error(requestOverrides.error);
      return;
    }

    const customEndpoints = Object.fromEntries(
      draftCustomEndpoints.map((url) => [
        url,
        { url, addedAt: Date.now(), lastUsed: undefined },
      ]),
    );
    const parsedMaxOutputTokens = Number.parseInt(maxOutputTokens, 10);
    const initialMeta = { ...(initialData?.meta ?? {}) };
    delete initialMeta.custom_endpoints;
    const meta: ProviderMeta = {
      ...initialMeta,
      apiFormat,
      apiKeyField: anthropicAuthField,
      isFullUrl,
      endpointAutoSelect,
      isPartner,
      partnerPromotionKey,
      impersonateClaudeCode,
      promptCacheRouting,
      codexChatReasoning,
      customUserAgent: customUserAgent.trim() || undefined,
      localProxyRequestOverrides: requestOverrides.overrides,
      maxOutputTokens:
        Number.isInteger(parsedMaxOutputTokens) && parsedMaxOutputTokens > 0
          ? parsedMaxOutputTokens
          : undefined,
    };
    if (!providerId && Object.keys(customEndpoints).length > 0) {
      meta.custom_endpoints = customEndpoints;
    }
    const payload: ProviderFormValues = {
      ...values,
      name,
      websiteUrl: values.websiteUrl?.trim() ?? "",
      notes: values.notes?.trim() ?? "",
      settingsConfig: JSON.stringify({ config: finalConfig }),
      presetId: selectedPresetId ?? undefined,
      presetCategory: category ?? "custom",
      isPartner,
      meta,
    };

    await onSubmit(payload);
  };

  const rawConfigError = useMemo(
    () => validateGrokBuildConfig(rawConfig),
    [rawConfig],
  );

  return (
    <Form {...form}>
      <form
        id="provider-form"
        {...dirtyTrackerProps}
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

        <BasicFormFields />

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
                markRawConfigBehindFields();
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
                markRawConfigBehindFields();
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
                markRawConfigBehindFields();
              }}
            />
          </FormItem>
        </div>

        <CodexFormFields
          appId="grokbuild"
          providerId={providerId}
          codexApiKey={apiKey}
          onApiKeyChange={handleApiKeyChange}
          category={category}
          shouldShowApiKeyLink={Boolean(websiteUrl)}
          websiteUrl={websiteUrl}
          isPartner={isPartner}
          partnerPromotionKey={partnerPromotionKey}
          shouldShowSpeedTest
          codexBaseUrl={baseUrl}
          onBaseUrlChange={handleBaseUrlChange}
          isFullUrl={isFullUrl}
          onFullUrlChange={setIsFullUrl}
          isEndpointModalOpen={isEndpointModalOpen}
          onEndpointModalToggle={setIsEndpointModalOpen}
          onCustomEndpointsChange={setDraftCustomEndpoints}
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          codexModel={upstreamModel}
          onModelChange={handleUpstreamModelChange}
          apiFormat={apiFormat}
          onApiFormatChange={handleApiFormatChange}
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
