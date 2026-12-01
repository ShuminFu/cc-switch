import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";

/**
 * The upstream `/models` list of the Codex form (CCS-1211). A change of
 * the request identity (base URL, full-URL flag, key, user agent) clears
 * the list and voids an in-flight response: the list can depend on the
 * key's model permissions.
 */
export function useCodexModelFetch({
  baseUrl,
  apiKey,
  isFullUrl,
  customUserAgent,
  providerId,
}: {
  baseUrl: string;
  apiKey: string;
  isFullUrl: boolean;
  customUserAgent: string;
  providerId?: string;
}) {
  const { t } = useTranslation();
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const seqRef = useRef(0);

  useEffect(() => {
    seqRef.current += 1;
    setFetchedModels((prev) => (prev.length === 0 ? prev : []));
  }, [baseUrl, isFullUrl, apiKey, customUserAgent]);

  const fetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    const seq = ++seqRef.current;
    setIsFetchingModels(true);
    fetchModelsForConfig(
      baseUrl,
      apiKey,
      isFullUrl,
      undefined,
      customUserAgent,
      undefined,
      providerId,
    )
      .then((models) => {
        if (seq !== seqRef.current) return;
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
        if (seq !== seqRef.current) return;
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => setIsFetchingModels(false));
  }, [baseUrl, apiKey, isFullUrl, customUserAgent, providerId, t]);

  return { fetchedModels, isFetchingModels, fetchModels };
}
