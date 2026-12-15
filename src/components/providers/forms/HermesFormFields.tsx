import { useTranslation } from "react-i18next";
import { useState, useRef, useCallback, useMemo } from "react";
import { FormLabel } from "@/components/ui/form";
import { Label } from "@/components/ui/label";
import { Input } from "@/components/ui/input";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { toast } from "sonner";
import { Download, Plus, Trash2, ChevronRight, Loader2 } from "lucide-react";
import { ApiKeySection, ModelDropdown } from "./shared";
import { ModelOrderButtons, moveItem } from "./shared/ModelOrderButtons";
import { validateEndpointUrl } from "@/utils/providerInputValidation";
import { fetchModelsForConfig, type FetchedModel } from "@/lib/api/model-fetch";
import { showFetchModelsError } from "./shared/showFetchModelsError";
import {
  hermesApiModes,
  type HermesApiMode,
  type HermesModel,
} from "@/config/hermesProviderPresets";
import type { ProviderCategory } from "@/types";

interface HermesFormFieldsProps {
  baseUrl: string;
  onBaseUrlChange: (value: string) => void;
  apiKey: string;
  onApiKeyChange: (value: string) => void;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  apiMode: HermesApiMode;
  onApiModeChange: (mode: HermesApiMode) => void;
  models: HermesModel[];
  onModelsChange: (models: HermesModel[]) => void;
  rateLimitDelay: number | undefined;
  onRateLimitDelayChange: (delay: number | undefined) => void;
}

type BaseUrlErrorCode = "empty" | "invalid" | "scheme";

const BASE_URL_ERROR_I18N_KEY: Record<BaseUrlErrorCode, string> = {
  empty: "hermes.form.baseUrlRequired",
  scheme: "hermes.form.baseUrlScheme",
  invalid: "hermes.form.baseUrlInvalid",
};

/**
 * Hermes 0.10.0+ rejects `base_url` entries that don't parse as proper URLs
 * (commit 2cdae233). Uses the validator shared by every app (FE-PROV-21).
 */
const validateBaseUrl = (raw: string): BaseUrlErrorCode | null =>
  validateEndpointUrl(raw);

export function HermesFormFields({
  baseUrl,
  onBaseUrlChange,
  apiKey,
  onApiKeyChange,
  category,
  shouldShowApiKeyLink,
  websiteUrl,
  isPartner,
  partnerPromotionKey,
  apiMode,
  onApiModeChange,
  models,
  onModelsChange,
  rateLimitDelay,
  onRateLimitDelayChange,
}: HermesFormFieldsProps) {
  const { t } = useTranslation();
  const [expandedModelKeys, setExpandedModelKeys] = useState<Set<string>>(
    new Set(),
  );
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const [baseUrlTouched, setBaseUrlTouched] = useState(false);

  const baseUrlErrorCode = useMemo(() => validateBaseUrl(baseUrl), [baseUrl]);
  const showBaseUrlError = baseUrlTouched && baseUrlErrorCode !== null;
  const baseUrlErrorMessage = baseUrlErrorCode
    ? t(BASE_URL_ERROR_I18N_KEY[baseUrlErrorCode])
    : "";

  // Stable list keys: a manual ref rather than UUID-in-state so adding/removing
  // rows doesn't re-mount unrelated inputs (would drop focus mid-typing).
  const modelKeysRef = useRef<string[]>([]);
  while (modelKeysRef.current.length < models.length) {
    modelKeysRef.current.push(crypto.randomUUID());
  }
  if (modelKeysRef.current.length > models.length) {
    modelKeysRef.current.length = models.length;
  }
  const modelKeys = modelKeysRef.current;

  const toggleModelDetails = (modelKey: string) => {
    setExpandedModelKeys((current) => {
      const next = new Set(current);
      if (next.has(modelKey)) next.delete(modelKey);
      else next.add(modelKey);
      return next;
    });
  };

  // Reorder models; the first one becomes model.default on switch
  // (FE-PROV-11).
  const handleMoveModel = (from: number, to: number) => {
    if (to < 0 || to >= models.length) return;
    modelKeysRef.current = moveItem(modelKeysRef.current, from, to);
    onModelsChange(moveItem(models, from, to));
  };

  const handleAddModel = () => {
    modelKeysRef.current.push(crypto.randomUUID());
    onModelsChange([
      ...models,
      { id: "", name: "", context_length: undefined },
    ]);
  };

  const handleFetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    setIsFetchingModels(true);
    fetchModelsForConfig(baseUrl, apiKey)
      .then((fetched) => {
        setFetchedModels(fetched);
        if (fetched.length === 0) {
          toast.info(t("providerForm.fetchModelsEmpty"));
        } else {
          toast.success(
            t("providerForm.fetchModelsSuccess", { count: fetched.length }),
          );
        }
      })
      .catch((err) => {
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => setIsFetchingModels(false));
  }, [baseUrl, apiKey, t]);

  const handleRemoveModel = (index: number) => {
    const removedKey = modelKeysRef.current[index];
    modelKeysRef.current.splice(index, 1);
    const next = [...models];
    next.splice(index, 1);
    onModelsChange(next);
    setExpandedModelKeys((current) => {
      const updated = new Set(current);
      updated.delete(removedKey);
      return updated;
    });
  };

  const handleModelChange = (
    index: number,
    field: keyof HermesModel,
    value: unknown,
  ) => {
    const next = [...models];
    next[index] = { ...next[index], [field]: value };
    onModelsChange(next);
  };

  return (
    <>
      <div className="space-y-2">
        <FormLabel htmlFor="hermes-api-mode">
          {t("hermes.form.apiMode", { defaultValue: "API Mode" })}
        </FormLabel>
        <Select
          value={apiMode}
          onValueChange={(v) => onApiModeChange(v as HermesApiMode)}
        >
          <SelectTrigger id="hermes-api-mode">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {hermesApiModes.map((mode) => (
              <SelectItem key={mode.value} value={mode.value}>
                {t(mode.labelKey)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <p className="text-xs text-muted-foreground">
          {t("hermes.form.apiModeHint", {
            defaultValue:
              "Provider API protocol. Choose the format that matches your endpoint.",
          })}
        </p>
      </div>

      <div className="space-y-2">
        <FormLabel htmlFor="hermes-baseurl">
          {t("providerForm.apiEndpoint", { defaultValue: "API Endpoint" })}
        </FormLabel>
        <ImeSafeInput
          id="hermes-baseurl"
          value={baseUrl}
          onValueChange={onBaseUrlChange}
          onBlur={() => setBaseUrlTouched(true)}
          placeholder="https://api.example.com/v1"
          aria-invalid={showBaseUrlError}
          className={
            showBaseUrlError
              ? "border-destructive focus-visible:ring-destructive"
              : undefined
          }
        />
        {showBaseUrlError ? (
          <p className="text-xs text-destructive">{baseUrlErrorMessage}</p>
        ) : (
          <p className="text-xs text-muted-foreground">
            {t("hermes.form.baseUrlHint", {
              defaultValue: "The API endpoint URL for this provider.",
            })}
          </p>
        )}
      </div>

      <ApiKeySection
        value={apiKey}
        onChange={onApiKeyChange}
        // Hermes 没有 OAuth-only 的免 key 官方供应商：即便是 official 预设
        // （如 Nous Research）也需用户自填 key，故不让 official 禁用输入框。
        category={category === "official" ? undefined : category}
        shouldShowLink={shouldShowApiKeyLink}
        websiteUrl={websiteUrl}
        isPartner={isPartner}
        partnerPromotionKey={partnerPromotionKey}
      />

      <div className="space-y-3 border-l border-border-default pl-3">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-normal leading-5">
            {t("hermes.form.models", { defaultValue: "Models" })}
          </h3>
          <div className="flex gap-1">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={handleFetchModels}
              disabled={isFetchingModels}
              className="h-7 gap-1"
            >
              {isFetchingModels ? (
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
              onClick={handleAddModel}
              className="h-7 gap-1"
            >
              <Plus className="h-3.5 w-3.5" />
              {t("hermes.form.addModel", { defaultValue: "Add model" })}
            </Button>
          </div>
        </div>

        {models.length === 0 ? (
          <p className="text-sm text-muted-foreground py-2">
            {t("hermes.form.noModels", {
              defaultValue:
                "No models configured. Switching to this provider won't change the default model.",
            })}
          </p>
        ) : (
          <div className="space-y-2">
            <div className="flex items-center gap-2 px-1 text-xs text-muted-foreground">
              <span className="w-9" />
              <span className="flex-1">
                {t("hermes.form.modelId", { defaultValue: "Model ID" })}
              </span>
              <span className="flex-1">
                {t("hermes.form.modelName", { defaultValue: "Display name" })}
              </span>
              <span className="w-7" />
              <span className="w-9" />
            </div>
            {models.map((model, index) => {
              const modelKey = modelKeys[index];
              const isExpanded = expandedModelKeys.has(modelKey);
              const detailsId = `hermes-model-details-${modelKey}`;
              return (
                <div key={modelKey} className="space-y-2">
                  <div className="flex items-center gap-2">
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      onClick={() => toggleModelDetails(modelKey)}
                      aria-label={t("hermes.form.toggleModelDetails", {
                        defaultValue: "Expand or collapse model details",
                      })}
                      aria-expanded={isExpanded}
                      aria-controls={detailsId}
                      className="h-9 w-9 shrink-0"
                    >
                      <ChevronRight
                        className={`h-4 w-4 transition-transform motion-reduce:transition-none ${
                          isExpanded ? "rotate-90" : ""
                        }`}
                      />
                    </Button>
                    <div className="flex min-w-0 flex-1 items-center gap-1">
                      <ImeSafeInput
                        id={`hermes-model-id-${modelKey}`}
                        value={model.id}
                        onValueChange={(value) =>
                          handleModelChange(index, "id", value)
                        }
                        placeholder={t("hermes.form.modelIdPlaceholder", {
                          defaultValue: "anthropic/claude-opus-5",
                        })}
                        aria-label={t("hermes.form.modelId", {
                          defaultValue: "Model ID",
                        })}
                        className="min-w-0 flex-1"
                      />
                      {fetchedModels.length > 0 && (
                        <ModelDropdown
                          models={fetchedModels}
                          onSelect={(id) => handleModelChange(index, "id", id)}
                        />
                      )}
                    </div>
                    <ImeSafeInput
                      id={`hermes-model-name-${modelKey}`}
                      value={model.name ?? ""}
                      onValueChange={(value) =>
                        handleModelChange(index, "name", value)
                      }
                      placeholder={t("hermes.form.modelNamePlaceholder", {
                        defaultValue: "Claude Opus 5",
                      })}
                      aria-label={t("hermes.form.modelName", {
                        defaultValue: "Display name",
                      })}
                      className="min-w-0 flex-1"
                    />
                    <ModelOrderButtons
                      index={index}
                      count={models.length}
                      onMove={handleMoveModel}
                      className="shrink-0"
                    />
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      onClick={() => handleRemoveModel(index)}
                      aria-label={t("hermes.form.removeModel", {
                        defaultValue: "Remove model",
                      })}
                      className="h-9 w-9 shrink-0 text-muted-foreground hover:text-destructive"
                    >
                      <Trash2 className="h-4 w-4" />
                    </Button>
                  </div>

                  {isExpanded && (
                    <div
                      id={detailsId}
                      className="ml-9 grid gap-3 border-l border-border-default pl-4 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_2.25rem]"
                    >
                      <div className="space-y-1">
                        <Label
                          htmlFor={`hermes-model-context-${modelKey}`}
                          className="text-xs font-normal text-muted-foreground"
                        >
                          {t("hermes.form.contextLength", {
                            defaultValue: "Context length",
                          })}
                        </Label>
                        <Input
                          id={`hermes-model-context-${modelKey}`}
                          type="text"
                          inputMode="numeric"
                          pattern="[0-9]*"
                          value={model.context_length ?? ""}
                          onChange={(e) => {
                            const value = e.target.value.replace(/[^\d]/g, "");
                            handleModelChange(
                              index,
                              "context_length",
                              value ? parseInt(value, 10) : undefined,
                            );
                          }}
                          placeholder="200000"
                        />
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}

        <p className="text-xs text-muted-foreground">
          {t("hermes.form.modelsHint", {
            defaultValue:
              "When activated, the first model becomes the Hermes default.",
          })}
        </p>
      </div>

      <div className="space-y-2 border-l border-border-default pl-3">
        <Label htmlFor="hermes-rate-limit-delay">
          {t("hermes.form.rateLimitDelay", {
            defaultValue: "Rate limit delay (seconds)",
          })}
        </Label>
        <Input
          id="hermes-rate-limit-delay"
          type="number"
          step="0.1"
          min="0"
          value={rateLimitDelay ?? ""}
          onChange={(e) => {
            const v = e.target.value;
            if (v === "") {
              onRateLimitDelayChange(undefined);
              return;
            }
            const n = parseFloat(v);
            onRateLimitDelayChange(
              Number.isFinite(n) && n >= 0 ? n : undefined,
            );
          }}
          placeholder="0.5"
        />
        <p className="text-xs text-muted-foreground">
          {t("hermes.form.rateLimitDelayHint", {
            defaultValue:
              "Minimum delay in seconds between consecutive requests (optional). Leave empty for no limit.",
          })}
        </p>
      </div>
    </>
  );
}
