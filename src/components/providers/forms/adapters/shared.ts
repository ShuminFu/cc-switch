import {
  useCallback,
  useLayoutEffect,
  useState,
  type MutableRefObject,
} from "react";
import { useWatch } from "react-hook-form";
import type { TFunction } from "i18next";
import {
  buildLocalProxyRequestOverrides,
  formatRequestOverrideObject,
} from "@/lib/requestOverrides";
import type { CustomEndpoint, ProviderCategory, ProviderMeta } from "@/types";
import type { PresetEntry } from "@/config/presetRegistry";
import { getProviderCodec, parseSettingsConfig } from "@/lib/providerCodecs";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import type {
  ProviderFormAdapterContext,
  ProviderFormAdapterHandle,
} from "./types";

/** Publish the adapter's submit handlers to the shell after every render. */
export function usePublishAdapterHandle(
  ref: MutableRefObject<ProviderFormAdapterHandle | null>,
  handle: ProviderFormAdapterHandle,
) {
  useLayoutEffect(() => {
    ref.current = handle;
  });
}

export const isPlainJsonObject = (value: unknown) =>
  !!value && typeof value === "object" && !Array.isArray(value);

/** Category that has user-supplied endpoint / key fields to check. */
export const needsEndpointAndKey = (category: ProviderCategory | undefined) =>
  category !== "official" && category !== "cloud_provider";

export const endpointRequiredIssue = (t: TFunction) =>
  t("providerForm.endpointRequired", {
    defaultValue: "API endpoint is required for non-official providers",
  });

export const apiKeyRequiredIssue = (t: TFunction) =>
  t("providerForm.apiKeyRequired", {
    defaultValue: "API Key is required for non-official providers",
  });

/** API-key link / partner info of the selected preset for this app. */
export function useAdapterApiKeyLink(ctx: ProviderFormAdapterContext) {
  const websiteUrl =
    useWatch({ control: ctx.form.control, name: "websiteUrl" }) ?? "";
  return useApiKeyLink({
    appId: ctx.appId,
    category: ctx.category,
    selectedPresetId: ctx.selectedPresetId,
    presetEntries: ctx.presetEntries as Parameters<
      typeof useApiKeyLink
    >[0]["presetEntries"],
    formWebsiteUrl: websiteUrl,
  });
}

/**
 * Whether the API key input is shown: always for a chosen preset / custom in
 * add mode, and in edit mode for non-official providers or configs that carry
 * a key slot.
 */
export function shouldShowApiKeyInput(
  ctx: ProviderFormAdapterContext,
): boolean {
  return (
    ctx.selectedPresetId !== null ||
    (ctx.isEditMode && needsEndpointAndKey(ctx.category)) ||
    (ctx.isEditMode &&
      getProviderCodec(ctx.appId).hasApiKeyField(
        parseSettingsConfig(ctx.settingsConfig),
      ))
  );
}

/**
 * Speed-test panel state shared by Claude / Codex / Gemini: auto-select flag
 * and, in add mode, the draft custom endpoints that become
 * `meta.custom_endpoints` on save.
 */
export function useEndpointDraftState(ctx: ProviderFormAdapterContext) {
  const [draftCustomEndpoints, setDraftState] = useState<string[]>([]);
  // Edit mode: whether the user applied endpoint changes in the panel. Only
  // then are they written, by the edit dialog after the provider is saved
  // (FE-PROV-10).
  const [endpointsTouched, setEndpointsTouched] = useState(false);
  const setDraftCustomEndpoints = useCallback((urls: string[]) => {
    setDraftState(urls);
    setEndpointsTouched(true);
  }, []);
  const pendingCustomEndpoints =
    ctx.isEditMode && endpointsTouched ? draftCustomEndpoints : undefined;
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => ctx.initialData?.meta?.endpointAutoSelect ?? true,
  );

  const toMeta = useCallback((): Partial<ProviderMeta> => {
    const meta: Partial<ProviderMeta> = { endpointAutoSelect };
    if (!ctx.isEditMode && draftCustomEndpoints.length > 0) {
      const now = Date.now();
      meta.custom_endpoints = Object.fromEntries(
        draftCustomEndpoints.map((url): [string, CustomEndpoint] => [
          url,
          { url, addedAt: now, lastUsed: undefined },
        ]),
      );
    }
    return meta;
  }, [ctx.isEditMode, draftCustomEndpoints, endpointAutoSelect]);

  return {
    draftCustomEndpoints,
    setDraftCustomEndpoints,
    pendingCustomEndpoints,
    endpointAutoSelect,
    setEndpointAutoSelect,
    toMeta,
  };
}

/**
 * Local-proxy request customisation shared by Claude and Codex: custom
 * User-Agent plus header/body override JSON.
 */
export function useLocalProxyOverridesState(ctx: ProviderFormAdapterContext) {
  const meta = ctx.initialData?.meta;
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => meta?.customUserAgent ?? "",
  );
  const [headersOverride, setHeadersOverride] = useState<string>(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.headers),
  );
  const [bodyOverride, setBodyOverride] = useState<string>(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.body),
  );

  const applies = ctx.category !== "official";

  const build = useCallback(
    () =>
      applies
        ? buildLocalProxyRequestOverrides(headersOverride, bodyOverride)
        : {},
    [applies, headersOverride, bodyOverride],
  );

  /** Hard error text when the override JSON is invalid. */
  const getError = useCallback(
    (t: TFunction): string | null => {
      const result = build();
      if (!result.error) return null;
      return t("providerForm.localProxyRequestOverridesInvalid", {
        defaultValue: "Local proxy request overrides format error: {{error}}",
        error: result.error,
      });
    },
    [build],
  );

  const toMeta = useCallback(
    (): Partial<ProviderMeta> => ({
      customUserAgent: applies
        ? customUserAgent.trim() || undefined
        : undefined,
      localProxyRequestOverrides: applies ? build().overrides : undefined,
    }),
    [applies, build, customUserAgent],
  );

  return {
    customUserAgent,
    setCustomUserAgent,
    headersOverride,
    setHeadersOverride,
    bodyOverride,
    setBodyOverride,
    getError,
    toMeta,
  };
}

/** Patch the RHF settingsConfig JSON in place (ignores unparsable text). */
export function updateSettingsJson(
  ctx: ProviderFormAdapterContext,
  updater: (config: Record<string, unknown>) => void,
) {
  const config = parseSettingsConfig(ctx.getSettingsConfig() || "{}");
  if (!config) return;
  updater(config);
  ctx.setSettingsConfig(JSON.stringify(config, null, 2));
}

export type ManagedOAuthProviderType =
  | "github_copilot"
  | "codex_oauth"
  | "xai_oauth";

/** Managed OAuth type declared by the selected preset (upstream #3879). */
export function getPresetProviderType(
  entry: PresetEntry | null | undefined,
): ManagedOAuthProviderType | undefined {
  const preset = entry?.preset;
  if (!preset || !("providerType" in preset)) return undefined;
  return preset.providerType === "github_copilot" ||
    preset.providerType === "codex_oauth" ||
    preset.providerType === "xai_oauth"
    ? preset.providerType
    : undefined;
}

/** The preset entry currently selected in the shell, if any. */
export function getSelectedPresetEntry(
  ctx: ProviderFormAdapterContext,
): PresetEntry | null {
  const id = ctx.selectedPresetId;
  if (!id || id === "custom") return null;
  return ctx.presetEntries.find((entry) => entry.id === id) ?? null;
}

const managedAccountUnavailable = (t: TFunction, defaultValue: string) =>
  t("managedAuth.selectedAccountNeedsReauth", { defaultValue });

/**
 * Status / login / account checks of managed OAuth bindings, shared by the
 * Claude and Codex adapters (upstream #3879, #6535). Returns a blocking error
 * or `null`.
 */
export function checkManagedOAuthReadiness(
  t: TFunction,
  checks: {
    copilot?: {
      status: { isStatusError: boolean; isStatusSuccess: boolean };
      isAuthenticated: boolean;
      selectedAccountId: string | null;
      accounts: Array<{ id: string }>;
    };
    codexExplicitSelectionMissing?: boolean;
    codex?: {
      status: { isStatusError: boolean; isStatusSuccess: boolean };
      isAuthenticated: boolean;
      selectedAccountId: string | null;
      defaultAccountId: string | null | undefined;
      accounts: Array<{
        id: string;
        is_default?: boolean;
        reauth_required?: boolean;
      }>;
    };
    xai?: {
      isAuthenticated: boolean;
      selectedAccountId: string | null;
      accounts: Array<{ id: string; requires_reauth?: boolean }>;
    };
  },
): string | null {
  const { copilot, codex, xai } = checks;
  if (copilot?.status.isStatusError) {
    return t("copilot.statusLoadFailed", {
      defaultValue: "无法加载 GitHub Copilot 账号状态，请重试。",
    });
  }
  if (copilot && !copilot.status.isStatusSuccess) {
    return t("copilot.statusLoading", {
      defaultValue: "正在加载 GitHub Copilot 账号状态，请稍后再试。",
    });
  }
  if (copilot && !copilot.isAuthenticated) {
    return t("copilot.loginRequired", {
      defaultValue: "请先登录 GitHub Copilot",
    });
  }
  if (checks.codexExplicitSelectionMissing) {
    return t("codexOauth.explicitSelectionRequired", {
      defaultValue: "请先选择登录方式",
    });
  }
  if (codex?.status.isStatusError) {
    return t("codexOauth.statusLoadFailed", {
      defaultValue: "无法加载 ChatGPT 账号状态，请重试。",
    });
  }
  if (codex && !codex.status.isStatusSuccess) {
    return t("codexOauth.statusLoading", {
      defaultValue: "正在加载 ChatGPT 账号状态，请稍后再试。",
    });
  }
  if (codex && !codex.isAuthenticated) {
    return t("codexOauth.loginRequired", {
      defaultValue: "请先登录 ChatGPT 账号",
    });
  }
  if (xai && !xai.isAuthenticated) {
    return t("xaiOauth.loginRequired", {
      defaultValue: "请先登录 xAI 账号",
    });
  }

  if (
    copilot &&
    copilot.selectedAccountId !== null &&
    !copilot.accounts.some(
      (account) => account.id === copilot.selectedAccountId,
    )
  ) {
    return t("managedAuth.selectedAccountUnavailable", {
      defaultValue: "已绑定账号不存在，请重新选择账号",
    });
  }
  if (codex) {
    const effectiveAccountId =
      codex.selectedAccountId ??
      codex.defaultAccountId ??
      codex.accounts.find((account) => account.is_default)?.id ??
      codex.accounts[0]?.id;
    const usable =
      !!effectiveAccountId &&
      codex.accounts.some(
        (account) =>
          account.id === effectiveAccountId && !account.reauth_required,
      );
    if (!usable) {
      return managedAccountUnavailable(t, "已绑定账号不存在或需要重新登录");
    }
  }
  if (
    xai &&
    xai.selectedAccountId !== null &&
    !xai.accounts.some(
      (account) =>
        account.id === xai.selectedAccountId && !account.requires_reauth,
    )
  ) {
    return managedAccountUnavailable(t, "已绑定 xAI 账号不存在或需要重新登录");
  }
  return null;
}
