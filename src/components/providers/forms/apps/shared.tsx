import { useEffect, useMemo, useState } from "react";
import type { UseFormReturn } from "react-hook-form";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { FormField, FormItem, FormMessage } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import JsonEditor from "@/components/JsonEditor";
import type { ProviderFormData } from "@/lib/schemas/provider";
import {
  buildLocalProxyRequestOverrides,
  formatRequestOverrideObject,
} from "@/lib/requestOverrides";
import { findPresetById } from "@/config/presetIds";
import type { ProviderCategory, ProviderMeta } from "@/types";
import type {
  AnyProviderPreset,
  LocalProxyRequestOverridesBuildResult,
  ManagedAuthHints,
  ProviderFormInitialData,
  ResolvedManagedAuth,
  StrategyContext,
  StrategyRuntime,
} from "./types";

/**
 * App-specific meta keys. The shell resets them before merging a strategy's
 * meta so stale values from the edited provider are cleared.
 */
export const CLEARED_APP_META: Partial<ProviderMeta> = {
  commonConfigEnabled: undefined,
  codexChatReasoning: undefined,
  promptCacheRouting: undefined,
  customUserAgent: undefined,
  localProxyRequestOverrides: undefined,
  apiFormat: undefined,
  apiKeyField: undefined,
  impersonateClaudeCode: undefined,
  maxOutputTokens: undefined,
  isFullUrl: undefined,
};

export function resolveManagedAuth(
  hints: ManagedAuthHints,
  initialData: ProviderFormInitialData | undefined,
): ResolvedManagedAuth {
  const initialType = initialData?.meta?.providerType;
  const isCopilotProvider =
    hints.presetProviderType === "github_copilot" ||
    initialType === "github_copilot" ||
    (hints.baseUrl ?? "").includes("githubcopilot.com");
  const isCodexOauthProvider =
    hints.presetProviderType === "codex_oauth" || initialType === "codex_oauth";
  return {
    providerType: hints.presetProviderType || initialType,
    isCopilotProvider,
    isCodexOauthProvider,
    usesOAuth:
      hints.presetRequiresOAuth === true ||
      isCopilotProvider ||
      isCodexOauthProvider,
  };
}

/** Category from `preset.category` only (Gemini / OpenCode / OpenClaw / Hermes). */
export const categoryOf = (
  preset: AnyProviderPreset,
): ProviderCategory | undefined => preset.category || undefined;

/** Category with the legacy `isOfficial` fallback (Claude / Codex). */
export const categoryOrOfficial = (
  preset: AnyProviderPreset,
): ProviderCategory | undefined =>
  preset.category ||
  ("isOfficial" in preset && preset.isOfficial ? "official" : undefined);

/** Form values for a preset (`form.reset` payload). */
export function presetFormValues(
  preset: AnyProviderPreset,
  settingsConfig: unknown,
  t: TFunction,
): ProviderFormData {
  return {
    name: preset.nameKey ? t(preset.nameKey) : preset.name,
    websiteUrl: preset.websiteUrl ?? "",
    settingsConfig: JSON.stringify(settingsConfig, null, 2),
    icon: preset.icon ?? "",
    iconColor: preset.iconColor ?? "",
  };
}

/** `endpointCandidates` of the bundled preset with `presetId`. */
export function presetEndpointCandidates(
  appId: string,
  presets: ReadonlyArray<{ name: string; endpointCandidates?: string[] }>,
  presetId: string,
): string[] {
  const preset = findPresetById(appId, presets, presetId);
  return Array.isArray(preset?.endpointCandidates)
    ? preset.endpointCandidates
    : [];
}

export function stringField(
  source: Record<string, unknown> | undefined,
  key: string,
): string[] {
  const value = source?.[key];
  return typeof value === "string" && value ? [value] : [];
}

export function envField(
  settingsConfig: Record<string, unknown>,
  key: string,
): string[] {
  const env = settingsConfig.env;
  return env && typeof env === "object"
    ? stringField(env as Record<string, unknown>, key)
    : [];
}

export function SettingsConfigErrorField({
  form,
}: {
  form: UseFormReturn<ProviderFormData>;
}) {
  return (
    <FormField
      control={form.control}
      name="settingsConfig"
      render={() => (
        <FormItem className="space-y-0">
          <FormMessage />
        </FormItem>
      )}
    />
  );
}

/** Raw JSON editor bound to `settingsConfig` (OpenCode / OpenClaw / Hermes). */
export function JsonSettingsEditor({
  ctx,
  placeholder,
}: {
  ctx: StrategyRuntime;
  placeholder: string;
}) {
  const { form, isDarkMode, t } = ctx;
  return (
    <>
      <div className="space-y-2">
        <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
        <JsonEditor
          value={form.getValues("settingsConfig")}
          onChange={(config) => form.setValue("settingsConfig", config)}
          placeholder={placeholder}
          rows={14}
          showValidation={true}
          language="json"
          darkMode={isDarkMode}
        />
      </div>
      <SettingsConfigErrorField form={form} />
    </>
  );
}

// ── Provider keys (OpenCode / OpenClaw / Hermes) ─────────────────────────

const PROVIDER_KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;

export interface ProviderKeyGuard {
  /** Keys already used by other providers (saved or live). */
  takenKeys: string[];
  /** The key is in the live config and can no longer be changed. */
  isLocked: boolean;
  /** Live provider ids are still loading in edit mode. */
  isLockStateLoading: boolean;
}

export function useProviderKeyGuard({
  ctx,
  existingKeys,
  liveIds,
  isLiveIdsLoading,
  active = true,
}: {
  ctx: StrategyContext;
  existingKeys: readonly string[];
  liveIds: readonly string[];
  isLiveIdsLoading: boolean;
  active?: boolean;
}): ProviderKeyGuard {
  const { providerId, isEditMode } = ctx;
  const takenKeys = useMemo(
    () =>
      active
        ? Array.from(
            new Set(
              [...existingKeys, ...liveIds].filter((key) => key !== providerId),
            ),
          )
        : [],
    [active, existingKeys, liveIds, providerId],
  );
  return {
    takenKeys,
    isLocked:
      active && isEditMode && !!providerId && liveIds.includes(providerId),
    isLockStateLoading: active && isEditMode && isLiveIdsLoading,
  };
}

/**
 * Hard validation of a provider key. `ns` is the i18n namespace holding the
 * `providerKey*` messages (`opencode`, `openclaw`, `hermes.form`).
 */
export function validateProviderKey(
  key: string,
  guard: ProviderKeyGuard,
  ns: string,
  t: TFunction,
): string | undefined {
  if (!key.trim()) return t(`${ns}.providerKeyRequired`);
  if (!PROVIDER_KEY_PATTERN.test(key)) return t(`${ns}.providerKeyInvalid`);
  if (guard.isLockStateLoading) {
    return t("providerForm.providerKeyStatusLoading");
  }
  if (!guard.isLocked && guard.takenKeys.includes(key)) {
    return t(`${ns}.providerKeyDuplicate`);
  }
  return undefined;
}

export function ProviderKeyField({
  id,
  ns,
  value,
  onChange,
  guard,
}: {
  id: string;
  ns: string;
  value: string;
  onChange: (value: string) => void;
  guard: ProviderKeyGuard;
}) {
  const { t } = useTranslation();
  const isDuplicate = guard.takenKeys.includes(value) && !guard.isLocked;
  const isInvalid = value.trim() !== "" && !PROVIDER_KEY_PATTERN.test(value);

  return (
    <div className="space-y-2">
      <Label htmlFor={id}>
        {t(`${ns}.providerKey`)}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <Input
        id={id}
        value={value}
        onChange={(e) =>
          onChange(e.target.value.toLowerCase().replace(/[^a-z0-9-]/g, ""))
        }
        placeholder={t(`${ns}.providerKeyPlaceholder`)}
        disabled={guard.isLocked || guard.isLockStateLoading}
        className={isDuplicate || isInvalid ? "border-destructive" : ""}
      />
      {isDuplicate && (
        <p className="text-xs text-destructive">
          {t(`${ns}.providerKeyDuplicate`)}
        </p>
      )}
      {isInvalid && (
        <p className="text-xs text-destructive">
          {t(`${ns}.providerKeyInvalid`)}
        </p>
      )}
      {!isDuplicate && !isInvalid && (
        <p className="text-xs text-muted-foreground">
          {guard.isLocked
            ? t(`${ns}.providerKeyLockedHint`)
            : t(`${ns}.providerKeyHint`)}
        </p>
      )}
    </div>
  );
}

// ── Local proxy extras (Claude / Codex) ──────────────────────────────────

export interface LocalProxyExtrasState {
  isFullUrl: boolean;
  setIsFullUrl: (value: boolean) => void;
  customUserAgent: string;
  setCustomUserAgent: (value: string) => void;
  headersOverride: string;
  setHeadersOverride: (value: string) => void;
  bodyOverride: string;
  setBodyOverride: (value: string) => void;
}

/** Full-URL mode, custom User-Agent and request overrides. */
export function useLocalProxyExtras(
  initialData: ProviderFormInitialData | undefined,
): LocalProxyExtrasState {
  const meta = initialData?.meta;
  const [isFullUrl, setIsFullUrl] = useState<boolean>(
    () => meta?.isFullUrl ?? false,
  );
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => meta?.customUserAgent ?? "",
  );
  const [headersOverride, setHeadersOverride] = useState<string>(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.headers),
  );
  const [bodyOverride, setBodyOverride] = useState<string>(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.body),
  );

  useEffect(() => {
    const next = initialData?.meta;
    setIsFullUrl(next?.isFullUrl ?? false);
    setCustomUserAgent(next?.customUserAgent ?? "");
    setHeadersOverride(
      formatRequestOverrideObject(next?.localProxyRequestOverrides?.headers),
    );
    setBodyOverride(
      formatRequestOverrideObject(next?.localProxyRequestOverrides?.body),
    );
  }, [initialData]);

  return {
    isFullUrl,
    setIsFullUrl,
    customUserAgent,
    setCustomUserAgent,
    headersOverride,
    setHeadersOverride,
    bodyOverride,
    setBodyOverride,
  };
}

export function buildExtrasOverrides(
  extras: LocalProxyExtrasState,
  category: ProviderCategory | undefined,
): LocalProxyRequestOverridesBuildResult {
  return category !== "official"
    ? buildLocalProxyRequestOverrides(
        extras.headersOverride,
        extras.bodyOverride,
      )
    : {};
}

export function extrasMeta(
  extras: LocalProxyExtrasState,
  category: ProviderCategory | undefined,
  overrides: LocalProxyRequestOverridesBuildResult,
): Partial<ProviderMeta> {
  const nonOfficial = category !== "official";
  return {
    customUserAgent: nonOfficial
      ? extras.customUserAgent.trim() || undefined
      : undefined,
    localProxyRequestOverrides: nonOfficial ? overrides.overrides : undefined,
    isFullUrl: nonOfficial && extras.isFullUrl ? true : undefined,
  };
}

/** Field props shared by `ClaudeFormFields` / `CodexFormFields`. */
export function extrasFieldProps(extras: LocalProxyExtrasState) {
  return {
    isFullUrl: extras.isFullUrl,
    onFullUrlChange: extras.setIsFullUrl,
    customUserAgent: extras.customUserAgent,
    onCustomUserAgentChange: extras.setCustomUserAgent,
    localProxyHeadersOverride: extras.headersOverride,
    onLocalProxyHeadersOverrideChange: extras.setHeadersOverride,
    localProxyBodyOverride: extras.bodyOverride,
    onLocalProxyBodyOverrideChange: extras.setBodyOverride,
  };
}
