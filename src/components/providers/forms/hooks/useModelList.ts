import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";

/**
 * Models offered by the provider's `/models` endpoint, for the "choose a
 * fetched model" dropdowns of the provider forms (CCS-614).
 */
export function useFetchedModels(baseUrl: string, apiKey: string) {
  const { t } = useTranslation();
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);

  const fetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    setIsFetchingModels(true);
    fetchModelsForConfig(baseUrl, apiKey)
      .then((models) => {
        setFetchedModels(models);
        if (models.length === 0) {
          toast.info(t("providerForm.fetchModelsEmpty"));
        } else {
          toast.success(
            t("providerForm.fetchModelsSuccess", { count: models.length }),
          );
        }
      })
      .catch((err) => showFetchModelsError(err, t))
      .finally(() => setIsFetchingModels(false));
  }, [baseUrl, apiKey, t]);

  return { fetchedModels, isFetchingModels, fetchModels };
}

/**
 * Array-backed model list state: stable row keys (so editing one row never
 * remounts the others and steals focus), per-row "advanced" expansion and
 * add / remove / update helpers.
 */
export function useModelList<M extends object>(
  models: M[],
  onModelsChange: (models: M[]) => void,
  createModel: () => M,
) {
  const [expanded, setExpanded] = useState<Record<number, boolean>>({});

  // Keys live in a ref rather than state: they must follow external list
  // changes (presets, raw edits) in the same render.
  const keysRef = useRef<string[]>([]);
  while (keysRef.current.length < models.length) {
    keysRef.current.push(crypto.randomUUID());
  }
  if (keysRef.current.length > models.length) {
    keysRef.current.length = models.length;
  }

  const addModel = () => {
    keysRef.current.push(crypto.randomUUID());
    onModelsChange([...models, createModel()]);
  };

  const removeModel = (index: number) => {
    keysRef.current.splice(index, 1);
    const next = [...models];
    next.splice(index, 1);
    onModelsChange(next);
    setExpanded((prev) => {
      const updated = { ...prev };
      delete updated[index];
      return updated;
    });
  };

  const updateModel = (index: number, patch: Partial<M>) => {
    const next = [...models];
    next[index] = { ...next[index], ...patch };
    onModelsChange(next);
  };

  const toggleExpanded = (index: number) =>
    setExpanded((prev) => ({ ...prev, [index]: !prev[index] }));

  return {
    keys: keysRef.current,
    isExpanded: (index: number) => expanded[index] ?? false,
    toggleExpanded,
    addModel,
    removeModel,
    updateModel,
  };
}
