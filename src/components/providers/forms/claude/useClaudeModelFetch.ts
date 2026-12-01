import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  copilotGetModels,
  copilotGetModelsForAccount,
  type CopilotModel,
} from "@/lib/api/copilot";
import {
  fetchCodexOauthModels,
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { providerPresets } from "@/config/claudeProviderPresets";

/** Where the Claude form's model pickers get their list from. */
export type ClaudeModelSource =
  | { kind: "copilot"; models: CopilotModel[]; loading: boolean }
  | { kind: "codexOauth"; models: FetchedModel[]; loading: boolean }
  | { kind: "generic"; models: FetchedModel[]; loading: boolean };

export interface UseClaudeModelFetchArgs {
  providerId?: string;
  baseUrl: string;
  apiKey: string;
  isFullUrl: boolean;
  customUserAgent: string;
  isCopilotPreset?: boolean;
  isCopilotAuthenticated?: boolean;
  selectedGitHubAccountId?: string | null;
  isCodexOauthPreset?: boolean;
  isCodexOauthAuthenticated?: boolean;
  selectedCodexAccountId?: string | null;
}

/**
 * The "fetch models" action of the Claude form (CCS-1211). Copilot and
 * Codex OAuth presets list the account's models; other providers query the
 * upstream `/models`. A change of the account voids an in-flight request.
 */
export function useClaudeModelFetch({
  providerId,
  baseUrl,
  apiKey,
  isFullUrl,
  customUserAgent,
  isCopilotPreset,
  isCopilotAuthenticated,
  selectedGitHubAccountId,
  isCodexOauthPreset,
  isCodexOauthAuthenticated,
  selectedCodexAccountId,
}: UseClaudeModelFetchArgs): { source: ClaudeModelSource; fetch: () => void } {
  const { t } = useTranslation();

  const [copilotModels, setCopilotModels] = useState<CopilotModel[]>([]);
  const [copilotLoading, setCopilotLoading] = useState(false);
  const copilotRequestRef = useRef(0);

  const [codexModels, setCodexModels] = useState<FetchedModel[]>([]);
  const [codexLoading, setCodexLoading] = useState(false);
  const codexRequestRef = useRef(0);

  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);

  const showModelFetchResult = useCallback(
    (count: number) => {
      if (count === 0) {
        toast.info(t("providerForm.fetchModelsEmpty"));
      } else {
        toast.success(t("providerForm.fetchModelsSuccess", { count }));
      }
    },
    [t],
  );

  const fetchGeneric = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    // While the base URL is still a preset's default, use that preset's
    // modelsUrl override and skip a failing candidate request (e.g. a
    // provider serving /models at the root rather than under /anthropic).
    const matchedPreset = providerPresets.find((p) => {
      const env = (p.settingsConfig as { env?: Record<string, string> })?.env;
      return env?.ANTHROPIC_BASE_URL === baseUrl;
    });

    setIsFetchingModels(true);
    fetchModelsForConfig(
      baseUrl,
      apiKey,
      isFullUrl,
      matchedPreset?.modelsUrl,
      customUserAgent,
      "anthropic",
      providerId,
    )
      .then((models) => {
        setFetchedModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => setIsFetchingModels(false));
  }, [
    baseUrl,
    apiKey,
    isFullUrl,
    customUserAgent,
    showModelFetchResult,
    providerId,
    t,
  ]);

  const fetchCopilot = useCallback(() => {
    if (!isCopilotAuthenticated) {
      toast.error(t("copilot.loginRequired"));
      return;
    }
    const requestId = copilotRequestRef.current + 1;
    copilotRequestRef.current = requestId;
    setCopilotLoading(true);
    const request = selectedGitHubAccountId
      ? copilotGetModelsForAccount(selectedGitHubAccountId)
      : copilotGetModels();

    request
      .then((models) => {
        if (copilotRequestRef.current !== requestId) return;
        setCopilotModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (copilotRequestRef.current !== requestId) return;
        console.warn("[Copilot] Failed to fetch models:", err);
        toast.error(t("copilot.loadModelsFailed"));
      })
      .finally(() => {
        if (copilotRequestRef.current === requestId) {
          setCopilotLoading(false);
        }
      });
  }, [
    isCopilotAuthenticated,
    selectedGitHubAccountId,
    showModelFetchResult,
    t,
  ]);

  const fetchCodexOauth = useCallback(() => {
    if (!isCodexOauthAuthenticated) {
      toast.error(t("codexOauth.loginRequired"));
      return;
    }
    const requestId = codexRequestRef.current + 1;
    codexRequestRef.current = requestId;
    setCodexLoading(true);
    fetchCodexOauthModels(selectedCodexAccountId)
      .then((models) => {
        if (codexRequestRef.current !== requestId) return;
        setCodexModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (codexRequestRef.current !== requestId) return;
        console.warn("[CodexOAuth] Failed to fetch models:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (codexRequestRef.current === requestId) {
          setCodexLoading(false);
        }
      });
  }, [
    isCodexOauthAuthenticated,
    selectedCodexAccountId,
    showModelFetchResult,
    t,
  ]);

  useEffect(() => {
    copilotRequestRef.current += 1;
    setCopilotModels([]);
    setCopilotLoading(false);
  }, [isCopilotPreset, isCopilotAuthenticated, selectedGitHubAccountId]);

  useEffect(() => {
    codexRequestRef.current += 1;
    setCodexModels([]);
    setCodexLoading(false);
  }, [isCodexOauthPreset, isCodexOauthAuthenticated, selectedCodexAccountId]);

  if (isCopilotPreset) {
    return {
      source: {
        kind: "copilot",
        models: copilotModels,
        loading: copilotLoading,
      },
      fetch: fetchCopilot,
    };
  }
  if (isCodexOauthPreset) {
    return {
      source: {
        kind: "codexOauth",
        models: codexModels,
        loading: codexLoading,
      },
      fetch: fetchCodexOauth,
    };
  }
  return {
    source: {
      kind: "generic",
      models: fetchedModels,
      loading: isFetchingModels,
    },
    fetch: fetchGeneric,
  };
}
