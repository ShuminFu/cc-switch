import type { TFunction } from "i18next";
import {
  claudeDesktopProviderPresets,
  type ClaudeDesktopProviderPreset,
} from "@/config/claudeDesktopProviderPresets";
import type {
  ClaudeApiFormat,
  ClaudeDesktopModelRoute,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import {
  clonePlainRecord,
  createRouteRow,
  isClaudeSafeRoute,
  normalizeProxyRows,
  type RouteRow,
} from "../helpers/claudeDesktopRoutes";
import type { AppFormAdapter, AppSubmitValues } from "./types";

export type ClaudeDesktopApiKeyField =
  | "ANTHROPIC_AUTH_TOKEN"
  | "ANTHROPIC_API_KEY";
export type ClaudeDesktopMode = "direct" | "proxy";

/** Everything the Claude Desktop form hands over on submit. */
export interface ClaudeDesktopSubmitState {
  name: string;
  /** Official providers use Claude Desktop's built-in first-party mode. */
  isOfficial: boolean;
  /** Copilot / Codex OAuth: the managed account replaces the API key. */
  usesManagedOAuth: boolean;
  baseUrl: string;
  apiKey: string;
  apiKeyField: ClaudeDesktopApiKeyField;
  mode: ClaudeDesktopMode;
  apiFormat: ClaudeApiFormat;
  routes: RouteRow[];
  providerType: ProviderMeta["providerType"];
  githubAccountId: string | null;
  codexAccountId: string | null;
  codexFastMode: boolean;
  /** Category of the chosen preset, if any. */
  presetCategory: ProviderCategory | undefined;
  initialSettingsConfig: Record<string, unknown> | undefined;
  initialMeta: ProviderMeta | undefined;
}

/** Form state a preset resets the Claude Desktop form to. */
export interface ClaudeDesktopPresetState {
  baseUrl: string;
  apiKey: string;
  apiKeyField: ClaudeDesktopApiKeyField;
  apiFormat: ClaudeApiFormat;
  mode: ClaudeDesktopMode;
  routes: RouteRow[];
}

const CUSTOM_STATE: ClaudeDesktopPresetState = {
  baseUrl: "",
  apiKey: "",
  apiKeyField: "ANTHROPIC_AUTH_TOKEN",
  apiFormat: "anthropic",
  mode: "direct",
  routes: [],
};

/** Official providers keep an empty env and no routing meta. */
function officialSubmitValues(
  state: ClaudeDesktopSubmitState,
): AppSubmitValues {
  const settingsConfig = clonePlainRecord(state.initialSettingsConfig);
  settingsConfig.env = {};
  const meta: ProviderMeta = { ...(state.initialMeta ?? {}) };
  delete meta.claudeDesktopMode;
  delete meta.claudeDesktopModelRoutes;
  delete meta.apiFormat;
  delete meta.endpointAutoSelect;
  delete meta.isFullUrl;
  return {
    settingsConfig: JSON.stringify(settingsConfig, null, 2),
    meta,
    presetCategory: "official",
  };
}

/**
 * Trimmed, non-empty route rows. In proxy mode the fixed Sonnet / Opus /
 * Fable / Haiku slots left empty inherit the first configured model (and
 * its label and 1M flag), so every tier resolves to a model; in direct mode
 * every model id must be Claude-safe.
 */
function routeEntries(
  state: ClaudeDesktopSubmitState,
): { entries: RouteRow[] } | { issue: string } {
  const entries = state.routes
    .map((route) => ({
      ...route,
      route: route.route.trim(),
      model: route.model.trim(),
      labelOverride: route.labelOverride.trim(),
    }))
    .filter((route) => route.route || route.model);

  if (state.mode === "proxy") {
    const primary = entries.find((route) => route.model);
    if (!primary) return { issue: "claudeDesktop.routesRequired" };
    for (const route of entries) {
      if (!route.model) {
        route.model = primary.model;
        if (!route.labelOverride) {
          route.labelOverride = primary.labelOverride || primary.model;
        }
        if (!route.supports1m) {
          route.supports1m = primary.supports1m;
        }
      }
    }
    return { entries };
  }

  const invalid = entries.find(
    (route) => !route.route || !isClaudeSafeRoute(route.route),
  );
  return invalid ? { issue: "claudeDesktop.directModelInvalid" } : { entries };
}

function collectClaudeDesktopSubmitValues(
  state: ClaudeDesktopSubmitState,
  t: TFunction,
): AppSubmitValues {
  if (!state.name.trim()) {
    return { blockingIssue: t("providerForm.fillSupplierName") };
  }
  if (state.isOfficial) return officialSubmitValues(state);
  if (!state.baseUrl.trim()) {
    return { blockingIssue: t("providerForm.fetchModelsNeedEndpoint") };
  }
  if (!state.usesManagedOAuth && !state.apiKey.trim()) {
    return { blockingIssue: t("providerForm.fetchModelsNeedApiKey") };
  }

  const routes = routeEntries(state);
  if ("issue" in routes) return { blockingIssue: t(routes.issue) };

  const baseUrl = state.baseUrl.trim().replace(/\/+$/, "");
  const settingsConfig = clonePlainRecord(state.initialSettingsConfig);
  const env = clonePlainRecord(settingsConfig.env);
  delete env.ANTHROPIC_AUTH_TOKEN;
  delete env.ANTHROPIC_API_KEY;
  settingsConfig.env = state.usesManagedOAuth
    ? { ...env, ANTHROPIC_BASE_URL: baseUrl }
    : {
        ...env,
        ANTHROPIC_BASE_URL: baseUrl,
        [state.apiKeyField]: state.apiKey.trim(),
      };

  const routeMap = routes.entries.reduce<
    Record<string, ClaudeDesktopModelRoute>
  >((acc, route) => {
    acc[route.route] = {
      model: state.mode === "direct" ? route.route : route.model || route.route,
      labelOverride:
        route.labelOverride ||
        (state.mode === "proxy" ? route.model : undefined),
      supports1m: route.supports1m || undefined,
    };
    return acc;
  }, {});

  const { providerType } = state;
  const meta: ProviderMeta = {
    ...(state.initialMeta ?? {}),
    claudeDesktopMode: state.mode,
    apiFormat: state.mode === "proxy" ? state.apiFormat : "anthropic",
  };
  meta.claudeDesktopModelRoutes = routeMap;
  meta.providerType = providerType;
  meta.authBinding =
    providerType === "github_copilot"
      ? {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId: state.githubAccountId ?? undefined,
        }
      : providerType === "codex_oauth"
        ? {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: state.codexAccountId ?? undefined,
          }
        : undefined;
  meta.codexFastMode =
    providerType === "codex_oauth" ? state.codexFastMode : undefined;
  delete meta.endpointAutoSelect;
  delete meta.isFullUrl;

  return {
    settingsConfig: JSON.stringify(settingsConfig, null, 2),
    meta,
    presetCategory: state.presetCategory,
  };
}

/**
 * Claude Desktop form logic (CCS-614). The form keeps its own layout (a
 * direct / proxy model route editor instead of the Claude Code fields) but
 * submits through this adapter like every other app.
 */
export const claudeDesktopFormAdapter = {
  appId: "claude-desktop" as const,
  presetEntries: () =>
    claudeDesktopProviderPresets.map((preset, index) => ({
      id: `claude-desktop-${index}`,
      preset,
    })),
  /** Hard errors only: the form has no "save anyway" prompt. */
  validate: () => [] as string[],
  /** Endpoint, key field, format, mode and routes of a preset (null: custom). */
  presetState: (
    preset: ClaudeDesktopProviderPreset | null,
  ): ClaudeDesktopPresetState => {
    if (!preset) return CUSTOM_STATE;
    return {
      baseUrl: preset.baseUrl,
      apiKey: "",
      apiKeyField: preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN",
      apiFormat: preset.apiFormat ?? "anthropic",
      mode: preset.mode,
      routes:
        preset.mode === "proxy" && preset.modelRoutes
          ? normalizeProxyRows(
              preset.modelRoutes.map((r) =>
                createRouteRow({
                  route: r.routeId,
                  model: r.upstreamModel,
                  labelOverride: r.labelOverride ?? "",
                  supports1m: r.supports1m,
                }),
              ),
            )
          : [],
    };
  },
  collectSubmitValues: collectClaudeDesktopSubmitValues,
} satisfies AppFormAdapter;
