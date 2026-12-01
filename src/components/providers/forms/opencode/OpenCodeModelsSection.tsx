/**
 * The models editor of the OpenCode form (CCS-1211): one row per model id
 * with name, delete and an expandable details panel.
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { ModelDropdown } from "../shared";
import { useFetchedModels } from "../hooks/useModelList";
import { ModelListHeader } from "../shared/ModelListEditor";
import { ModelIdInput } from "./DeferredKeyInputs";
import { OpenCodeModelDetails } from "./OpenCodeModelDetails";
import {
  renameKey,
  updateModel,
  withModelLimit,
  withoutKey,
  type OpenCodeModels,
} from "./opencodeModelEdits";

/** Which model rows show their details; follows renames and removals. */
function useExpandedModels() {
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const update = (fn: (next: Set<string>) => void) =>
    setExpanded((prev) => {
      const next = new Set(prev);
      fn(next);
      return next;
    });
  return {
    has: (key: string) => expanded.has(key),
    toggle: (key: string) =>
      update((next) => (next.has(key) ? next.delete(key) : next.add(key))),
    remove: (key: string) => update((next) => next.delete(key)),
    rename: (oldKey: string, newKey: string) => {
      if (!expanded.has(oldKey)) return;
      update((next) => {
        next.delete(oldKey);
        next.add(newKey);
      });
    },
  };
}

export function OpenCodeModelsSection({
  baseUrl,
  apiKey,
  models,
  onModelsChange,
}: {
  baseUrl: string;
  apiKey: string;
  models: OpenCodeModels;
  onModelsChange: (models: OpenCodeModels) => void;
}) {
  const { t } = useTranslation();
  const { fetchedModels, isFetchingModels, fetchModels } = useFetchedModels(
    baseUrl,
    apiKey,
  );
  const expanded = useExpandedModels();

  const handleModelIdChange = (oldKey: string, newKey: string) => {
    if (oldKey === newKey || !newKey.trim()) return;
    onModelsChange(renameKey(models, oldKey, newKey));
    expanded.rename(oldKey, newKey);
  };

  return (
    <div className="space-y-3">
      <ModelListHeader
        title={t("opencode.models")}
        addLabel={t("opencode.addModel")}
        onAdd={() =>
          onModelsChange({ ...models, [`model-${Date.now()}`]: { name: "" } })
        }
        onFetch={fetchModels}
        isFetching={isFetchingModels}
      />

      {Object.keys(models).length === 0 ? (
        <p className="text-sm text-muted-foreground py-2">
          {t("opencode.noModels")}
        </p>
      ) : (
        <div className="space-y-2">
          <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
            <span className="w-9" />
            <span className="flex-1">{t("opencode.modelId")}</span>
            <span className="flex-1">{t("opencode.modelName")}</span>
            <span className="w-9" />
          </div>
          {Object.entries(models).map(([key, model]) => (
            <div key={key} className="space-y-2">
              <div className="flex items-center gap-2">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => expanded.toggle(key)}
                  aria-label={t("opencode.toggleModelDetails")}
                  className="h-9 w-9 shrink-0"
                >
                  <ChevronRight
                    className={cn(
                      "h-4 w-4 transition-transform",
                      expanded.has(key) && "rotate-90",
                    )}
                  />
                </Button>
                <div className="flex gap-1 flex-1">
                  <ModelIdInput
                    modelId={key}
                    onChange={(newId) => handleModelIdChange(key, newId)}
                    placeholder={t("opencode.modelId")}
                  />
                  {fetchedModels.length > 0 && (
                    <ModelDropdown
                      models={fetchedModels}
                      onSelect={(id) => handleModelIdChange(key, id)}
                    />
                  )}
                </div>
                <Input
                  value={model.name}
                  onChange={(e) =>
                    onModelsChange(
                      updateModel(models, key, (m) => ({
                        ...m,
                        name: e.target.value,
                      })),
                    )
                  }
                  placeholder={t("opencode.modelName")}
                  className="flex-1"
                />
                <Button
                  aria-label={t("common.delete")}
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => {
                    onModelsChange(withoutKey(models, key));
                    expanded.remove(key);
                  }}
                  className="h-9 w-9 text-muted-foreground hover:text-destructive"
                >
                  <Trash2 className="h-4 w-4" />
                </Button>
              </div>

              {expanded.has(key) && (
                <OpenCodeModelDetails
                  modelKey={key}
                  model={model}
                  onModelChange={(next) =>
                    onModelsChange({ ...models, [key]: next })
                  }
                  onLimitChange={(limitKey, value) => {
                    const next = withModelLimit(models, key, limitKey, value);
                    if (next) onModelsChange(next);
                  }}
                />
              )}
            </div>
          ))}
        </div>
      )}

      <p className="text-xs text-muted-foreground">
        {t("opencode.modelsHint")}
      </p>
    </div>
  );
}
