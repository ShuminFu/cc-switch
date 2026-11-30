import { useTranslation } from "react-i18next";
import { useState, useMemo, useEffect, type ReactNode } from "react";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { ChevronDown, ChevronRight } from "lucide-react";
import { ApiKeySection } from "./shared";
import {
  ModelListEditor,
  type ModelListSchema,
} from "./shared/ModelListEditor";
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

const TEMPLATE_TOKEN_RE = /\$\{[^}]+\}/g;

/**
 * Hermes 0.10.0+ rejects `base_url` entries that don't parse as proper URLs
 * (commit 2cdae233). Validate client-side so the error surfaces before the
 * request ever reaches Hermes' startup.
 */
function validateBaseUrl(raw: string): BaseUrlErrorCode | null {
  const trimmed = raw.trim();
  if (!trimmed) return "empty";
  // Presets like KAT-Coder embed `${VAR}` tokens — swap them before URL parse.
  const candidate = trimmed.replace(TEMPLATE_TOKEN_RE, "placeholder");
  let u: URL;
  try {
    u = new URL(candidate);
  } catch {
    return "invalid";
  }
  if (!u.protocol.startsWith("http")) return "scheme";
  if (!u.hostname) return "invalid";
  return null;
}

interface AdvancedSectionProps {
  open: boolean;
  onOpenChange: (next: boolean) => void;
  labelKey: string;
  children: ReactNode;
}

function AdvancedSection({
  open,
  onOpenChange,
  labelKey,
  children,
}: AdvancedSectionProps) {
  const { t } = useTranslation();
  return (
    <Collapsible open={open} onOpenChange={onOpenChange}>
      <CollapsibleTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="h-7 gap-1 text-xs text-muted-foreground hover:text-foreground"
        >
          {open ? (
            <ChevronDown className="h-3.5 w-3.5" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5" />
          )}
          {t(labelKey)}
        </Button>
      </CollapsibleTrigger>
      <CollapsibleContent className="space-y-3 pt-2">
        {children}
      </CollapsibleContent>
    </Collapsible>
  );
}

/** Hermes rows: only the context length override is app-specific. */
function HermesModelAdvanced({
  model,
  update,
}: {
  model: HermesModel;
  update: (patch: Partial<HermesModel>) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-1">
      <label className="text-xs text-muted-foreground">
        {t("hermes.form.contextLength")}
      </label>
      <Input
        type="number"
        value={model.context_length ?? ""}
        onChange={(e) =>
          update({
            context_length: e.target.value
              ? parseInt(e.target.value)
              : undefined,
          })
        }
        placeholder="200000"
      />
    </div>
  );
}

// The first entry is the default written to model.default on switch.
const HERMES_MODEL_LIST: ModelListSchema<HermesModel> = {
  title: { key: "hermes.form.models" },
  add: { key: "hermes.form.addModel" },
  empty: { key: "hermes.form.noModels" },
  hint: { key: "hermes.form.modelsHint" },
  primary: { key: "hermes.form.primaryModel" },
  fallback: { key: "hermes.form.fallbackModel" },
  modelId: { key: "hermes.form.modelId" },
  modelIdPlaceholder: {
    key: "hermes.form.modelIdPlaceholder",
    defaultValue: "anthropic/claude-opus-4-8",
  },
  modelName: { key: "hermes.form.modelName" },
  modelNamePlaceholder: {
    key: "hermes.form.modelNamePlaceholder",
    defaultValue: "Claude Opus 4.8",
  },
  advanced: { key: "hermes.form.advancedOptions" },
  createModel: () => ({ id: "", name: "", context_length: undefined }),
  renderAdvanced: (model, update) => (
    <HermesModelAdvanced model={model} update={update} />
  ),
};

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
  const [baseUrlTouched, setBaseUrlTouched] = useState(false);
  const [providerAdvancedOpen, setProviderAdvancedOpen] = useState(
    rateLimitDelay !== undefined,
  );

  // Auto-expand when a preset switch brings in a value so the user sees it;
  // don't force-collapse on clear, to avoid yanking the panel shut mid-edit.
  useEffect(() => {
    if (rateLimitDelay !== undefined) {
      setProviderAdvancedOpen(true);
    }
  }, [rateLimitDelay]);

  const baseUrlErrorCode = useMemo(() => validateBaseUrl(baseUrl), [baseUrl]);
  const showBaseUrlError = baseUrlTouched && baseUrlErrorCode !== null;
  const baseUrlErrorMessage = baseUrlErrorCode
    ? t(BASE_URL_ERROR_I18N_KEY[baseUrlErrorCode])
    : "";

  return (
    <>
      <div className="space-y-2">
        <FormLabel htmlFor="hermes-api-mode">
          {t("hermes.form.apiMode")}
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
          {t("hermes.form.apiModeHint")}
        </p>
      </div>

      <div className="space-y-2">
        <FormLabel htmlFor="hermes-baseurl">
          {t("hermes.form.baseUrl")}
        </FormLabel>
        <Input
          id="hermes-baseurl"
          value={baseUrl}
          onChange={(e) => onBaseUrlChange(e.target.value)}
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
            {t("hermes.form.baseUrlHint")}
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

      <ModelListEditor
        schema={HERMES_MODEL_LIST}
        models={models}
        onModelsChange={onModelsChange}
        baseUrl={baseUrl}
        apiKey={apiKey}
      />

      <AdvancedSection
        open={providerAdvancedOpen}
        onOpenChange={setProviderAdvancedOpen}
        labelKey="hermes.form.providerAdvanced"
      >
        <div className="space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("hermes.form.rateLimitDelay")}
          </label>
          <Input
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
            {t("hermes.form.rateLimitDelayHint")}
          </p>
        </div>
      </AdvancedSection>
    </>
  );
}
