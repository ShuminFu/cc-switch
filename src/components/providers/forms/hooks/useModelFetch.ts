import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";

export interface UseModelFetchOptions {
  baseUrl: string;
  apiKey: string;
  isFullUrl?: boolean;
  modelsUrl?: string;
  customUserAgent?: string;
}

/**
 * Fetches the model list of a provider endpoint (CCS-245).
 *
 * The list belongs to one request identity (base URL, API key, full-URL flag,
 * models URL and User-Agent). When any of them changes the list is cleared
 * and a response still in flight is ignored, so the dropdown and the toasts
 * never show models for another endpoint or key.
 */
export function useModelFetch({
  baseUrl,
  apiKey,
  isFullUrl,
  modelsUrl,
  customUserAgent,
}: UseModelFetchOptions) {
  const { t } = useTranslation();
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetching, setIsFetching] = useState(false);
  // Incremented by every request and by every identity change or unmount; a
  // response whose number is no longer current is dropped.
  const requestSeqRef = useRef(0);
  // Updated during render: the reset effect below runs only after the commit,
  // so a response that settles in between must still see the new identity.
  const identity = JSON.stringify([
    baseUrl,
    apiKey,
    isFullUrl ?? null,
    modelsUrl ?? null,
    customUserAgent ?? null,
  ]);
  const identityRef = useRef(identity);
  identityRef.current = identity;

  useEffect(() => {
    setFetchedModels((prev) => (prev.length === 0 ? prev : []));
    setIsFetching(false);
    return () => {
      requestSeqRef.current += 1;
    };
  }, [baseUrl, apiKey, isFullUrl, modelsUrl, customUserAgent]);

  const fetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }

    const seq = ++requestSeqRef.current;
    const isCurrent = () =>
      seq === requestSeqRef.current && identity === identityRef.current;
    setIsFetching(true);
    fetchModelsForConfig(baseUrl, apiKey, isFullUrl, modelsUrl, customUserAgent)
      .then((models) => {
        if (!isCurrent()) return;
        setFetchedModels(models);
        if (models.length === 0) {
          toast.info(t("providerForm.fetchModelsEmpty"));
        } else {
          toast.success(
            t("providerForm.fetchModelsSuccess", { count: models.length }),
          );
        }
      })
      .catch((err) => {
        if (!isCurrent()) return;
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (isCurrent()) setIsFetching(false);
      });
  }, [baseUrl, apiKey, isFullUrl, modelsUrl, customUserAgent, identity, t]);

  return { fetchedModels, isFetching, fetchModels };
}
