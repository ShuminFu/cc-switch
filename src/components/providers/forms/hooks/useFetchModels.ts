import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { logger } from "@/lib/log";

export interface FetchModelsConfig {
  baseUrl: string;
  apiKey: string;
  isFullUrl?: boolean;
  modelsUrl?: string;
  customUserAgent?: string;
}

export interface UseFetchModelsOptions {
  /** Replaces the default "N models fetched" / "no models" toast. */
  onFetched?: (models: FetchedModel[]) => void;
  /** Trim baseUrl/apiKey before the missing-field check and the request. */
  trim?: boolean;
}

/**
 * Model fetching for provider forms (REF-25).
 *
 * Every request gets a sequence number; a result is applied only while it is
 * still the latest request *and* the connection settings it was made with are
 * still current. Editing the base URL / key, starting another fetch or
 * unmounting cancels the in-flight one, so a slow response for an old URL can
 * never overwrite the list (or toast) for the new one.
 */
export function useFetchModels(
  config: FetchModelsConfig,
  options: UseFetchModelsOptions = {},
) {
  const { t } = useTranslation();
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetching, setIsFetching] = useState(false);
  const seqRef = useRef(0);
  const onFetchedRef = useRef(options.onFetched);
  onFetchedRef.current = options.onFetched;

  const trim = options.trim ?? false;
  const baseUrl = trim ? config.baseUrl.trim() : config.baseUrl;
  const apiKey = trim ? config.apiKey.trim() : config.apiKey;
  const { isFullUrl, modelsUrl, customUserAgent } = config;

  // Connection settings changed (or unmount): drop whatever is in flight.
  useEffect(() => {
    return () => {
      seqRef.current += 1;
      setIsFetching(false);
    };
  }, [baseUrl, apiKey, isFullUrl, modelsUrl, customUserAgent]);

  const fetchModels = useCallback(
    (override?: Partial<FetchModelsConfig>) => {
      const url = override?.baseUrl ?? baseUrl;
      const key = override?.apiKey ?? apiKey;
      if (!url || !key) {
        showFetchModelsError(null, t, {
          hasApiKey: !!key,
          hasBaseUrl: !!url,
        });
        return;
      }
      const seq = ++seqRef.current;
      setIsFetching(true);
      const optional: [boolean?, string?, string?] = [
        override?.isFullUrl ?? isFullUrl,
        override?.modelsUrl ?? modelsUrl,
        override?.customUserAgent ?? customUserAgent,
      ];
      // Drop trailing unset arguments so the call reads like the plain
      // two-argument form when nothing optional applies.
      while (optional.length > 0 && optional[optional.length - 1] === undefined)
        optional.pop();
      fetchModelsForConfig(url, key, ...optional)
        .then((models) => {
          if (seq !== seqRef.current) return;
          setFetchedModels(models);
          if (onFetchedRef.current) {
            onFetchedRef.current(models);
          } else if (models.length === 0) {
            toast.info(t("providerForm.fetchModelsEmpty"));
          } else {
            toast.success(
              t("providerForm.fetchModelsSuccess", { count: models.length }),
            );
          }
        })
        .catch((err) => {
          if (seq !== seqRef.current) return;
          logger.warn("[ModelFetch] Failed:", err);
          showFetchModelsError(err, t);
        })
        .finally(() => {
          if (seq === seqRef.current) setIsFetching(false);
        });
    },
    [baseUrl, apiKey, isFullUrl, modelsUrl, customUserAgent, t],
  );

  return { fetchedModels, setFetchedModels, isFetching, fetchModels };
}
