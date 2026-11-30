import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  ChevronRight,
  Download,
  Loader2,
  Plus,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { useFetchedModels, useModelList } from "../hooks/useModelList";
import { ModelDropdown } from "./ModelDropdown";

/** i18n key, with an optional default for keys missing in some locales. */
type Text = { key: string; defaultValue?: string };

/** What differs between the apps that share the model list editor. */
export interface ModelListSchema<M extends { id: string; name?: string }> {
  title: Text;
  add: Text;
  empty: Text;
  hint: Text;
  primary: Text;
  fallback: Text;
  modelId: Text;
  modelIdPlaceholder: Text;
  modelName: Text;
  modelNamePlaceholder: Text;
  advanced: Text;
  /** A new, empty row. */
  createModel: () => M;
  /** App-specific fields inside a row's collapsible "advanced" section. */
  renderAdvanced: (model: M, update: (patch: Partial<M>) => void) => ReactNode;
}

/** Title row with the "fetch models" and "add" buttons. */
export function ModelListHeader({
  title,
  addLabel,
  onAdd,
  onFetch,
  isFetching,
}: {
  title: ReactNode;
  addLabel: string;
  onAdd: () => void;
  onFetch: () => void;
  isFetching: boolean;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex items-center justify-between">
      <FormLabel>{title}</FormLabel>
      <div className="flex gap-1">
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={onFetch}
          disabled={isFetching}
          className="h-7 gap-1"
        >
          {isFetching ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <Download className="h-3.5 w-3.5" />
          )}
          {t("providerForm.fetchModels")}
        </Button>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={onAdd}
          className="h-7 gap-1"
        >
          <Plus className="h-3.5 w-3.5" />
          {addLabel}
        </Button>
      </div>
    </div>
  );
}

/**
 * Ordered model list (first entry = primary, the rest = fallbacks) with a
 * fetched-model picker per row (CCS-614). Used by the OpenClaw and Hermes
 * forms; the schema supplies labels, new rows and the advanced fields.
 */
export function ModelListEditor<M extends { id: string; name?: string }>({
  schema,
  models,
  onModelsChange,
  baseUrl,
  apiKey,
}: {
  schema: ModelListSchema<M>;
  models: M[];
  onModelsChange: (models: M[]) => void;
  /** Endpoint and key used to fetch the provider's model list. */
  baseUrl: string;
  apiKey: string;
}) {
  const { t } = useTranslation();
  const text = (value: Text) =>
    value.defaultValue === undefined
      ? t(value.key)
      : t(value.key, { defaultValue: value.defaultValue });
  const list = useModelList(models, onModelsChange, schema.createModel);
  const { fetchedModels, isFetchingModels, fetchModels } = useFetchedModels(
    baseUrl,
    apiKey,
  );

  return (
    <div className="space-y-3">
      <ModelListHeader
        title={text(schema.title)}
        addLabel={text(schema.add)}
        onAdd={list.addModel}
        onFetch={fetchModels}
        isFetching={isFetchingModels}
      />

      {models.length === 0 ? (
        <p className="text-sm text-muted-foreground py-2">
          {text(schema.empty)}
        </p>
      ) : (
        <div className="space-y-4">
          {models.map((model, index) => (
            <div
              key={list.keys[index]}
              className="p-3 border border-border/50 rounded-lg space-y-3"
            >
              <div className="flex items-center">
                <span
                  className={`text-[10px] font-medium px-1.5 py-0.5 rounded ${
                    index === 0
                      ? "bg-blue-500/15 text-blue-600 dark:text-blue-400"
                      : "bg-muted text-muted-foreground"
                  }`}
                >
                  {index === 0 ? text(schema.primary) : text(schema.fallback)}
                </span>
              </div>

              <div className="flex items-center gap-2">
                <div className="flex-1 space-y-1">
                  <label className="text-xs text-muted-foreground">
                    {text(schema.modelId)}
                  </label>
                  <div className="flex gap-1">
                    <Input
                      value={model.id}
                      onChange={(e) =>
                        list.updateModel(index, {
                          id: e.target.value,
                        } as Partial<M>)
                      }
                      placeholder={text(schema.modelIdPlaceholder)}
                      className="flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) =>
                          list.updateModel(index, { id } as Partial<M>)
                        }
                      />
                    )}
                  </div>
                </div>
                <div className="flex-1 space-y-1">
                  <label className="text-xs text-muted-foreground">
                    {text(schema.modelName)}
                  </label>
                  <Input
                    value={model.name ?? ""}
                    onChange={(e) =>
                      list.updateModel(index, {
                        name: e.target.value,
                      } as Partial<M>)
                    }
                    placeholder={text(schema.modelNamePlaceholder)}
                  />
                </div>
                <Button
                  aria-label={t("common.delete")}
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => list.removeModel(index)}
                  className="h-9 w-9 mt-5 text-muted-foreground hover:text-destructive"
                >
                  <Trash2 className="h-4 w-4" />
                </Button>
              </div>

              <Collapsible
                open={list.isExpanded(index)}
                onOpenChange={() => list.toggleExpanded(index)}
              >
                <CollapsibleTrigger asChild>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 gap-1 text-xs text-muted-foreground hover:text-foreground"
                  >
                    {list.isExpanded(index) ? (
                      <ChevronDown className="h-3.5 w-3.5" />
                    ) : (
                      <ChevronRight className="h-3.5 w-3.5" />
                    )}
                    {text(schema.advanced)}
                  </Button>
                </CollapsibleTrigger>
                <CollapsibleContent className="space-y-3 pt-2">
                  {schema.renderAdvanced(model, (patch) =>
                    list.updateModel(index, patch),
                  )}
                </CollapsibleContent>
              </Collapsible>
            </div>
          ))}
        </div>
      )}

      <p className="text-xs text-muted-foreground">{text(schema.hint)}</p>
    </div>
  );
}
