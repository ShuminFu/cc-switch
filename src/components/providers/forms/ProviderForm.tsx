import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type SyntheticEvent,
} from "react";
import { useForm, useWatch } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import { settingsApi, type AppId } from "@/lib/api";
import { useDarkMode } from "@/hooks/useDarkMode";
import type { CustomEndpoint, ProviderCategory, ProviderMeta } from "@/types";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import {
  openclawProviderPresets,
  rebaseOpenClawSuggestedDefaults,
  type OpenClawProviderPreset,
  type OpenClawSuggestedDefaults,
} from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import { isNonNegativeDecimalString } from "@/types/usage";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { BasicFormFields } from "./BasicFormFields";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "./GrokBuildProviderForm";
import {
  ProviderAdvancedConfig,
  type PricingModelSourceOption,
} from "./ProviderAdvancedConfig";
import {
  useApiKeyLink,
  useCodexOauth,
  useCopilotAuth,
  useProviderCategory,
} from "./hooks";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { useSettingsQuery } from "@/lib/query";
import {
  CLAUDE_DEFAULT_CONFIG,
  CODEX_DEFAULT_CONFIG,
  GEMINI_DEFAULT_CONFIG,
  OPENCODE_DEFAULT_CONFIG,
  OPENCLAW_DEFAULT_CONFIG,
  normalizePricingSource,
} from "./helpers/opencodeFormUtils";
import { HERMES_DEFAULT_CONFIG } from "./hooks/useHermesFormState";
import {
  buildProviderMeta,
  resolveManagedProviderFlags,
} from "./helpers/buildProviderMeta";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { invalidateSettings } from "@/lib/query/keys";
import { ClaudeProviderEditor } from "./editors/ClaudeProviderEditor";
import { CodexProviderEditor } from "./editors/CodexProviderEditor";
import { GeminiProviderEditor } from "./editors/GeminiProviderEditor";
import { AdditiveProviderEditor } from "./editors/AdditiveProviderEditor";
import type {
  PresetEntry,
  ProviderEditorHandle,
  ProviderEditorProps,
} from "./editors/types";

export { normalizeCodexCatalogModelsForSave } from "./helpers/buildAppSettings";

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  /**
   * Called once with `true` when the user first edits the form (typing,
   * toggling, picking a preset, fetching models...), so the host dialog can
   * confirm before discarding the edits.
   */
  onDirtyChange?: (isDirty: boolean) => void;
  initialData?: {
    name?: string;
    websiteUrl?: string;
    notes?: string;
    settingsConfig?: Record<string, unknown>;
    category?: ProviderCategory;
    meta?: ProviderMeta;
    icon?: string;
    iconColor?: string;
  };
  showButtons?: boolean;
  isProxyTakeover?: boolean;
}

// Clicks on these count as an edit (preset cards, checkboxes, switches,
// select options, "Fetch models" and similar buttons).
const EDITING_CLICK_TARGETS =
  'button, input, select, textarea, label, [role="checkbox"], [role="switch"], [role="radio"], [role="option"], [role="menuitem"]';

export function ProviderForm({ onDirtyChange, ...props }: ProviderFormProps) {
  const dirtyRef = useRef(false);
  const markDirty = useCallback(
    (event: SyntheticEvent) => {
      if (dirtyRef.current || !onDirtyChange) return;
      if (event.type === "click") {
        const target = event.target as Element | null;
        if (!target?.closest?.(EDITING_CLICK_TARGETS)) return;
      }
      dirtyRef.current = true;
      onDirtyChange(true);
    },
    [onDirtyChange],
  );

  let body: ReactNode;
  if (props.appId === "claude-desktop") {
    body = <ClaudeDesktopProviderForm {...props} />;
  } else if (props.appId === "grokbuild") {
    body = <GrokBuildProviderForm {...props} />;
  } else {
    body = <ProviderFormFull {...props} />;
  }

  return (
    <div
      className="contents"
      onInputCapture={markDirty}
      onChangeCapture={markDirty}
      onClickCapture={markDirty}
    >
      {body}
    </div>
  );
}

const DEFAULT_SETTINGS_CONFIG: Partial<Record<AppId, string>> = {
  codex: CODEX_DEFAULT_CONFIG,
  gemini: GEMINI_DEFAULT_CONFIG,
  opencode: OPENCODE_DEFAULT_CONFIG,
  openclaw: OPENCLAW_DEFAULT_CONFIG,
  hermes: HERMES_DEFAULT_CONFIG,
};

const toPresetEntries = (
  appId: AppId,
  presets: PresetEntry["preset"][],
): PresetEntry[] =>
  presets.map((preset, index) => ({ id: `${appId}-${index}`, preset }));

function buildPresetEntries(appId: AppId): PresetEntry[] {
  switch (appId) {
    case "codex":
      return toPresetEntries(appId, codexProviderPresets);
    case "gemini":
      return toPresetEntries(appId, geminiProviderPresets);
    case "opencode":
      return toPresetEntries(appId, opencodeProviderPresets);
    case "openclaw":
      return toPresetEntries(appId, openclawProviderPresets);
    case "hermes":
      return toPresetEntries(appId, hermesProviderPresets);
    default:
      return toPresetEntries(
        "claude",
        providerPresets.filter((p) => !p.hidden),
      );
  }
}

const initialPricingConfig = (meta?: ProviderMeta) => ({
  enabled:
    meta?.costMultiplier !== undefined ||
    meta?.pricingModelSource !== undefined,
  costMultiplier: meta?.costMultiplier,
  pricingModelSource: normalizePricingSource(meta?.pricingModelSource),
});

/**
 * Shared shell for the Claude / Codex / Gemini / OpenCode / OpenClaw / Hermes
 * editors: preset selection, basic fields, pricing, managed-account state,
 * the soft-issue dialog and the submit pipeline. Everything app-specific lives
 * in the per-app editor behind {@link ProviderEditorHandle}.
 */
function ProviderFormFull({
  appId,
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onUniversalPresetSelect,
  onManageUniversalProviders,
  onSubmittingChange,
  initialData,
  showButtons = true,
  isProxyTakeover = false,
}: ProviderFormProps) {
  if (appId === "claude-desktop") {
    throw new Error("ProviderFormFull should not receive claude-desktop");
  }

  const { t } = useTranslation();
  const isEditMode = Boolean(initialData);
  const queryClient = useQueryClient();
  const { data: settingsData } = useSettingsQuery();
  const showCommonConfigNotice =
    settingsData != null && settingsData.commonConfigConfirmed !== true;
  const isDarkMode = useDarkMode();
  const editorRef = useRef<ProviderEditorHandle>(null);

  const handleCommonConfigConfirm = async () => {
    try {
      if (settingsData) {
        await settingsApi.save({ commonConfigConfirmed: true });
        await invalidateSettings(queryClient);
      }
    } catch (error) {
      console.error("Failed to save commonConfigConfirmed:", error);
    }
  };

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [activePreset, setActivePreset] = useState<{
    id: string;
    category?: ProviderCategory;
    isPartner?: boolean;
    partnerPromotionKey?: string;
    suggestedDefaults?: OpenClawSuggestedDefaults;
  } | null>(null);
  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    [],
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => initialData?.meta?.endpointAutoSelect ?? true,
  );
  const [pricingConfig, setPricingConfig] = useState<{
    enabled: boolean;
    costMultiplier?: string;
    pricingModelSource: PricingModelSourceOption;
  }>(() => initialPricingConfig(initialData?.meta));

  const presetEntries = useMemo(() => buildPresetEntries(appId), [appId]);
  const { category } = useProviderCategory({
    selectedPresetId,
    presetEntries,
    isEditMode,
    initialCategory: initialData?.category,
  });
  const isAnyOmoCategory =
    appId === "opencode" && (category === "omo" || category === "omo-slim");

  useEffect(() => {
    setSelectedPresetId(initialData ? null : "custom");
    setActivePreset(null);
    setEndpointAutoSelect(initialData?.meta?.endpointAutoSelect ?? true);
    setPricingConfig(initialPricingConfig(initialData?.meta));
  }, [appId, initialData]);

  const defaultValues: ProviderFormData = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig, null, 2)
        : (DEFAULT_SETTINGS_CONFIG[appId] ?? CLAUDE_DEFAULT_CONFIG),
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialData, appId],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues,
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;

  // Layout effect: the reset must land before the editors' own (passive)
  // mount effects, which may write settingsConfig (e.g. common config).
  useLayoutEffect(() => {
    form.reset(defaultValues);
  }, [defaultValues, form]);

  const handleSettingsConfigChange = useCallback(
    (config: string) => {
      form.setValue("settingsConfig", config);
    },
    [form],
  );

  // Reactive copy of settingsConfig for display sync, and a getter that
  // handlers use to read the latest editor text at call time. Hooks must not
  // rebuild the config from a render-time snapshot (that drops raw edits).
  const watchedSettingsConfig =
    useWatch({ control: form.control, name: "settingsConfig" }) ?? "";
  const getSettingsConfig = useCallback(
    () => form.getValues("settingsConfig"),
    [form],
  );

  // Soft validation: business-rule issues (empty / missing values) the user
  // may choose to save anyway.
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingFormValues, setPendingFormValues] =
    useState<ProviderFormData | null>(null);
  // The confirm-dialog path bypasses react-hook-form's isSubmitting.
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  // Managed-account (Copilot / Codex OAuth) state. Shown by the Claude
  // editor, but persisted for any app whose stored meta names such a provider.
  const { isAuthenticated: isCopilotAuthenticated } = useCopilotAuth();
  const { isAuthenticated: isCodexOauthAuthenticated } = useCodexOauth();
  const [selectedGitHubAccountId, setSelectedGitHubAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "github_copilot"));
  const [selectedCodexAccountId, setSelectedCodexAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "codex_oauth"));
  const [codexFastMode, setCodexFastMode] = useState<boolean>(
    () => initialData?.meta?.codexFastMode ?? false,
  );

  const presetCategoryLabels: Record<string, string> = useMemo(
    () => ({
      official: t("providerForm.categoryOfficial", {
        defaultValue: "官方",
      }),
      cn_official: t("providerForm.categoryCnOfficial", {
        defaultValue: "国内官方",
      }),
      aggregator: t("providerForm.categoryAggregation", {
        defaultValue: "聚合服务",
      }),
      third_party: t("providerForm.categoryThirdParty", {
        defaultValue: "第三方",
      }),
      omo: "OMO",
    }),
    [t],
  );


  // The link only depends on the selected preset / category, not on appId
  // (every app rendered here shows it), so a single call serves all editors.
  const apiKeyLink = useApiKeyLink({
    appId,
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
  });

  const getManagedFlags = () =>
    resolveManagedProviderFlags({
      ...(editorRef.current?.getManagedAuthHints() ?? { baseUrl: "" }),
      storedProviderType: initialData?.meta?.providerType,
    });

  const handleSubmit = async (values: ProviderFormData) => {
    const editor = editorRef.current;
    if (!editor) return;

    // Editor hard errors (invalid overrides / unparseable editors / provider
    // key) block the save outright.
    const editorValidation = editor.validate();
    if (editorValidation.blocked) return;

    const issues: string[] = [...editorValidation.leadingIssues];

    if (!values.name.trim()) {
      issues.push(
        t("providerForm.fillSupplierName", {
          defaultValue: "请填写供应商名称",
        }),
      );
    }

    const costMultiplier = pricingConfig.costMultiplier?.trim();
    if (
      pricingConfig.enabled &&
      costMultiplier &&
      !isNonNegativeDecimalString(costMultiplier)
    ) {
      toast.error(
        t("settings.globalProxy.defaultCostMultiplierInvalid", {
          defaultValue: "成本倍率必须为非负数",
        }),
      );
      return;
    }

    // Not logged in to a managed account: the token does not exist, so a
    // saved provider could never work.
    const { isCopilotProvider, isCodexOauthProvider } = getManagedFlags();
    if (isCopilotProvider && !isCopilotAuthenticated) {
      toast.error(
        t("copilot.loginRequired", {
          defaultValue: "请先登录 GitHub Copilot",
        }),
      );
      return;
    }
    if (isCodexOauthProvider && !isCodexOauthAuthenticated) {
      toast.error(
        t("codexOauth.loginRequired", {
          defaultValue: "请先登录 ChatGPT 账号",
        }),
      );
      return;
    }

    issues.push(...editorValidation.trailingIssues);

    if (issues.length > 0) {
      setSoftIssues(issues);
      setPendingFormValues(values);
      return;
    }

    await performSubmit(values);
  };

  const performSubmit = async (values: ProviderFormData) => {
    const editor = editorRef.current;
    if (!editor) return;

    const editorPatch = editor.buildMetaPatch();
    if (!editorPatch) return;
    const settingsConfig = editor.buildSettings(values);
    if (settingsConfig === null) return;

    const payload: ProviderFormValues = {
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      settingsConfig,
    };

    const providerKey = editor.getProviderKey();
    if (providerKey !== undefined) {
      payload.providerKey = providerKey;
    }

    if (isAnyOmoCategory && !payload.presetCategory) {
      payload.presetCategory = category;
    }

    if (activePreset) {
      payload.presetId = activePreset.id;
      if (activePreset.category) {
        payload.presetCategory = activePreset.category;
      }
      // OpenClaw: align preset model refs with the actual submitted provider key.
      if (activePreset.suggestedDefaults) {
        payload.suggestedDefaults =
          appId === "openclaw" && payload.providerKey
            ? rebaseOpenClawSuggestedDefaults(
                activePreset.suggestedDefaults,
                payload.providerKey,
              )
            : activePreset.suggestedDefaults;
      }
    }

    if (!isEditMode && draftCustomEndpoints.length > 0) {
      const now = Date.now();
      const customEndpointsToSave: Record<string, CustomEndpoint> =
        Object.fromEntries(
          draftCustomEndpoints.map((url) => [
            url,
            { url, addedAt: now, lastUsed: undefined },
          ]),
        );
      const mergedMeta = mergeProviderMeta(
        initialData?.meta,
        customEndpointsToSave,
      );
      if (mergedMeta !== undefined) {
        payload.meta = mergedMeta;
      }
    }

    const { templateProviderType } = editor.getManagedAuthHints();
    payload.meta = buildProviderMeta({
      baseMeta:
        payload.meta ??
        (initialData?.meta ? { ...initialData.meta } : undefined),
      activePreset,
      endpointAutoSelect,
      // New providers take providerType from the preset, edits keep the stored one.
      providerType: templateProviderType || initialData?.meta?.providerType,
      flags: getManagedFlags(),
      selectedGitHubAccountId,
      selectedCodexAccountId,
      codexFastMode,
      pricing: pricingConfig,
      editorPatch,
    });

    await onSubmit(payload);
  };

  // New mode: start from the same clean preset-scoped state a preset switch uses.
  useEffect(() => {
    if (!initialData) {
      editorRef.current?.resetPresetScopedState(null);
      setDraftCustomEndpoints([]);
    }
  }, [appId, initialData]);

  const handlePresetChange = (value: string) => {
    const editor = editorRef.current;
    setSelectedPresetId(value);
    const entry =
      value === "custom"
        ? undefined
        : presetEntries.find((item) => item.id === value);
    // Reset state that belongs to the chosen preset so nothing leaks from a
    // previously selected one.
    editor?.resetPresetScopedState(entry?.preset ?? null);
    setDraftCustomEndpoints([]);

    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);
      editor?.applyCustomPreset();
      return;
    }
    if (!entry || !editor) {
      return;
    }

    const preset = entry.preset;
    setActivePreset({
      id: value,
      category: preset.category,
      isPartner: preset.isPartner,
      partnerPromotionKey: preset.partnerPromotionKey,
      // Only OpenClaw applies a preset's suggested default models.
      suggestedDefaults:
        appId === "openclaw"
          ? (preset as OpenClawProviderPreset).suggestedDefaults
          : undefined,
    });

    const presetValues = editor.applyPreset(preset);
    form.reset({
      name:
        presetValues.name ?? (preset.nameKey ? t(preset.nameKey) : preset.name),
      websiteUrl: preset.websiteUrl ?? "",
      settingsConfig: presetValues.settingsConfig,
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
  };

  const renderBasicFields = (beforeNameSlot?: ReactNode) => (
    <BasicFormFields form={form} beforeNameSlot={beforeNameSlot} />
  );

  const editorProps: ProviderEditorProps = {
    appId,
    form,
    providerId,
    initialData,
    isEditMode,
    category,
    selectedPresetId,
    presetEntries,
    watchedSettingsConfig,
    getSettingsConfig,
    onSettingsConfigChange: handleSettingsConfigChange,
    apiKeyLink,
    shouldShowSpeedTest:
      category !== "official" && category !== "cloud_provider",
    endpointAutoSelect,
    onEndpointAutoSelectChange: setEndpointAutoSelect,
    onDraftCustomEndpointsChange: setDraftCustomEndpoints,
    isDarkMode,
    renderBasicFields,
  };

  const isAdditiveApp =
    appId === "opencode" || appId === "openclaw" || appId === "hermes";

  const editor =
    appId === "codex" ? (
      <CodexProviderEditor
        ref={editorRef}
        {...editorProps}
        isProxyTakeover={isProxyTakeover}
      />
    ) : appId === "gemini" ? (
      <GeminiProviderEditor ref={editorRef} {...editorProps} />
    ) : isAdditiveApp ? (
      <AdditiveProviderEditor key={appId} ref={editorRef} {...editorProps} />
    ) : (
      <ClaudeProviderEditor
        ref={editorRef}
        {...editorProps}
        managedAuth={{
          isCopilotAuthenticated,
          selectedGitHubAccountId,
          onGitHubAccountSelect: setSelectedGitHubAccountId,
          isCodexOauthAuthenticated,
          selectedCodexAccountId,
          onCodexAccountSelect: setSelectedCodexAccountId,
          codexFastMode,
          onCodexFastModeChange: setCodexFastMode,
        }}
      />
    );

  const clearPending = () => {
    setSoftIssues(null);
    setPendingFormValues(null);
  };

  return (
    <>
      <Form {...form}>
        <form
          id="provider-form"
          onSubmit={form.handleSubmit(handleSubmit)}
          className="space-y-6 glass rounded-xl p-6 border border-white/10"
        >
          {!initialData && (
            <ProviderPresetSelector
              selectedPresetId={selectedPresetId}
              presetEntries={presetEntries}
              presetCategoryLabels={presetCategoryLabels}
              onPresetChange={handlePresetChange}
              onUniversalPresetSelect={onUniversalPresetSelect}
              onManageUniversalProviders={onManageUniversalProviders}
              category={category}
            />
          )}

          {editor}

          {!isAdditiveApp && (
            <ProviderAdvancedConfig
              pricingConfig={pricingConfig}
              onPricingConfigChange={setPricingConfig}
            />
          )}

          {showButtons && (
            <div className="flex justify-end gap-2">
              <Button variant="outline" type="button" onClick={onCancel}>
                {t("common.cancel")}
              </Button>
              <Button
                type="submit"
                disabled={isSubmitting || isConfirmSubmitting}
              >
                {submitLabel}
              </Button>
            </div>
          )}
        </form>
      </Form>

      <ConfirmDialog
        isOpen={showCommonConfigNotice}
        variant="info"
        title={t("confirm.commonConfig.title")}
        message={t("confirm.commonConfig.message")}
        confirmText={t("confirm.commonConfig.confirm")}
        onConfirm={() => void handleCommonConfigConfirm()}
        onCancel={() => void handleCommonConfigConfirm()}
      />

      <ConfirmDialog
        isOpen={softIssues !== null && softIssues.length > 0}
        variant="info"
        title={t("providerForm.softValidation.title", {
          defaultValue: "配置存在以下问题",
        })}
        message={
          (softIssues ?? []).map((issue) => `• ${issue}`).join("\n") +
          "\n\n" +
          t("providerForm.softValidation.hint", {
            defaultValue:
              "仍要保存吗？保存后切换此供应商时可能失败，可以之后再补全。",
          })
        }
        confirmText={t("providerForm.softValidation.saveAnyway", {
          defaultValue: "仍要保存",
        })}
        cancelText={t("common.cancel")}
        onConfirm={async () => {
          if (isConfirmSubmitting) return;
          const values = pendingFormValues;
          if (!values) {
            clearPending();
            return;
          }
          setIsConfirmSubmitting(true);
          try {
            await performSubmit(values);
            clearPending();
          } catch (error) {
            console.error("[ProviderForm] soft-confirm submit failed:", error);
            // Keep the dialog and pending values so the user can retry or cancel.
          } finally {
            setIsConfirmSubmitting(false);
          }
        }}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          clearPending();
        }}
      />
    </>
  );
}

export type ProviderFormValues = ProviderFormData & {
  presetId?: string;
  presetCategory?: ProviderCategory;
  meta?: ProviderMeta;
  providerKey?: string; // OpenCode/OpenClaw: user-defined provider key
  suggestedDefaults?: OpenClawSuggestedDefaults; // OpenClaw: suggested default model configuration
};
