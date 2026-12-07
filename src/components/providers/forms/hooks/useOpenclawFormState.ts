import { useState, useCallback, useMemo } from "react";
import type { OpenClawModel, OpenClawProviderConfig } from "@/types";
import type { AppId } from "@/lib/api";
import { useProvidersQuery } from "@/lib/query/queries";
import { isPlainObject } from "@/lib/requestOverrides";
import { OPENCLAW_DEFAULT_CONFIG } from "../helpers/opencodeFormUtils";
import { useSettingsConfigSync } from "./useSettingsConfigSync";

interface UseOpenclawFormStateParams {
  initialData?: {
    settingsConfig?: Record<string, unknown>;
  };
  appId: AppId;
  providerId?: string;
  onSettingsConfigChange: (config: string) => void;
  getSettingsConfig: () => string;
  /**
   * Current settingsConfig JSON. When given, the fields re-sync from edits
   * made outside this hook (e.g. the JSON editor).
   */
  settingsConfig?: string;
}

export const OPENCLAW_DEFAULT_USER_AGENT =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:148.0) Gecko/20100101 Firefox/148.0";

/** HTTP header names are case-insensitive. */
export function findUserAgentKey(headers: unknown): string | undefined {
  if (!isPlainObject(headers)) return undefined;
  return Object.keys(headers).find((key) => key.toLowerCase() === "user-agent");
}

export interface OpenclawFormState {
  openclawProviderKey: string;
  setOpenclawProviderKey: (key: string) => void;
  openclawBaseUrl: string;
  openclawApiKey: string;
  openclawApi: string;
  openclawModels: OpenClawModel[];
  openclawUserAgent: boolean;
  existingOpenclawKeys: string[];
  handleOpenclawBaseUrlChange: (baseUrl: string) => void;
  handleOpenclawApiKeyChange: (apiKey: string) => void;
  handleOpenclawApiChange: (api: string) => void;
  handleOpenclawModelsChange: (models: OpenClawModel[]) => void;
  handleOpenclawUserAgentChange: (enabled: boolean) => void;
  resetOpenclawState: (config?: OpenClawProviderConfig) => void;
}

function parseOpenclawField<T>(
  initialData: UseOpenclawFormStateParams["initialData"],
  field: string,
  fallback: T,
): T {
  try {
    const config = JSON.parse(
      initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig)
        : OPENCLAW_DEFAULT_CONFIG,
    );
    return (config[field] as T) || fallback;
  } catch {
    return fallback;
  }
}

export function useOpenclawFormState({
  initialData,
  appId,
  providerId,
  onSettingsConfigChange,
  getSettingsConfig,
  settingsConfig,
}: UseOpenclawFormStateParams): OpenclawFormState {
  // Query existing providers for duplicate key checking
  const { data: openclawProvidersData } = useProvidersQuery("openclaw");
  const existingOpenclawKeys = useMemo(() => {
    if (!openclawProvidersData?.providers) return [];
    return Object.keys(openclawProvidersData.providers).filter(
      (k) => k !== providerId,
    );
  }, [openclawProvidersData?.providers, providerId]);

  const [openclawProviderKey, setOpenclawProviderKey] = useState<string>(() => {
    if (appId !== "openclaw") return "";
    return providerId || "";
  });

  const [openclawBaseUrl, setOpenclawBaseUrl] = useState<string>(() => {
    if (appId !== "openclaw") return "";
    return parseOpenclawField(initialData, "baseUrl", "");
  });

  const [openclawApiKey, setOpenclawApiKey] = useState<string>(() => {
    if (appId !== "openclaw") return "";
    return parseOpenclawField(initialData, "apiKey", "");
  });

  const [openclawApi, setOpenclawApi] = useState<string>(() => {
    if (appId !== "openclaw") return "openai-completions";
    return parseOpenclawField(initialData, "api", "openai-completions");
  });

  const [openclawModels, setOpenclawModels] = useState<OpenClawModel[]>(() => {
    if (appId !== "openclaw") return [];
    return parseOpenclawField<OpenClawModel[]>(initialData, "models", []);
  });

  const [openclawUserAgent, setOpenclawUserAgent] = useState<boolean>(() => {
    if (appId !== "openclaw") return true;
    const headers = parseOpenclawField<unknown>(initialData, "headers", {});
    return findUserAgentKey(headers) !== undefined;
  });

  const applyConfigToState = useCallback(
    (config?: OpenClawProviderConfig | Record<string, unknown>) => {
      const stringField = (value: unknown, fallback: string) =>
        typeof value === "string" && value ? value : fallback;

      setOpenclawBaseUrl(stringField(config?.baseUrl, ""));
      setOpenclawApiKey(stringField(config?.apiKey, ""));
      setOpenclawApi(stringField(config?.api, "openai-completions"));
      setOpenclawModels(
        Array.isArray(config?.models) ? (config.models as OpenClawModel[]) : [],
      );
      setOpenclawUserAgent(findUserAgentKey(config?.headers) !== undefined);
    },
    [],
  );

  const markWritten = useSettingsConfigSync({
    enabled: appId === "openclaw",
    settingsConfig,
    applyConfig: applyConfigToState,
  });

  const updateOpenclawConfig = useCallback(
    (updater: (config: Record<string, any>) => void) => {
      try {
        const config = JSON.parse(
          getSettingsConfig() || OPENCLAW_DEFAULT_CONFIG,
        );
        updater(config);
        const next = JSON.stringify(config, null, 2);
        markWritten(next);
        onSettingsConfigChange(next);
      } catch {
        // ignore
      }
    },
    [getSettingsConfig, markWritten, onSettingsConfigChange],
  );

  const handleOpenclawBaseUrlChange = useCallback(
    (baseUrl: string) => {
      setOpenclawBaseUrl(baseUrl);
      updateOpenclawConfig((config) => {
        config.baseUrl = baseUrl.trim().replace(/\/+$/, "");
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawApiKeyChange = useCallback(
    (apiKey: string) => {
      setOpenclawApiKey(apiKey);
      updateOpenclawConfig((config) => {
        config.apiKey = apiKey;
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawApiChange = useCallback(
    (api: string) => {
      setOpenclawApi(api);
      updateOpenclawConfig((config) => {
        config.api = api;
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawModelsChange = useCallback(
    (models: OpenClawModel[]) => {
      setOpenclawModels(models);
      updateOpenclawConfig((config) => {
        config.models = models;
      });
    },
    [updateOpenclawConfig],
  );

  const handleOpenclawUserAgentChange = useCallback(
    (enabled: boolean) => {
      setOpenclawUserAgent(enabled);
      updateOpenclawConfig((config) => {
        // Only the User-Agent entry is managed here; other headers (custom
        // auth, X-*) and a preset's own UA value are kept.
        const headers: Record<string, unknown> = isPlainObject(config.headers)
          ? { ...config.headers }
          : {};
        const userAgentKey = findUserAgentKey(headers);
        if (enabled) {
          const key = userAgentKey ?? "User-Agent";
          headers[key] = headers[key] || OPENCLAW_DEFAULT_USER_AGENT;
        } else if (userAgentKey) {
          delete headers[userAgentKey];
        }

        if (Object.keys(headers).length > 0) {
          config.headers = headers;
        } else {
          delete config.headers;
        }
      });
    },
    [updateOpenclawConfig],
  );

  const resetOpenclawState = useCallback(
    (config?: OpenClawProviderConfig) => {
      setOpenclawProviderKey("");
      applyConfigToState(config);
    },
    [applyConfigToState],
  );

  return {
    openclawProviderKey,
    setOpenclawProviderKey,
    openclawBaseUrl,
    openclawApiKey,
    openclawApi,
    openclawModels,
    openclawUserAgent,
    existingOpenclawKeys,
    handleOpenclawBaseUrlChange,
    handleOpenclawApiKeyChange,
    handleOpenclawApiChange,
    handleOpenclawModelsChange,
    handleOpenclawUserAgentChange,
    resetOpenclawState,
  };
}
