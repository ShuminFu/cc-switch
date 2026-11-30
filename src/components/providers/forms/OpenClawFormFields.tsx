import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Checkbox } from "@/components/ui/checkbox";
import { ApiKeySection } from "./shared";
import {
  ModelListEditor,
  type ModelListSchema,
} from "./shared/ModelListEditor";
import { openclawApiProtocols } from "@/config/openclawProviderPresets";
import type { ProviderCategory, OpenClawModel } from "@/types";

type CostField = "input" | "output" | "cacheRead" | "cacheWrite";

/** Cost with one field replaced; a non-numeric entry clears that field. */
function withCost(
  model: OpenClawModel,
  costField: CostField,
  value: string,
): Pick<OpenClawModel, "cost"> {
  const numValue = parseFloat(value);
  const currentCost = model.cost || { input: 0, output: 0 };
  return {
    cost: {
      ...currentCost,
      [costField]: isNaN(numValue) ? undefined : numValue,
    },
  };
}

/** OpenClaw rows: reasoning, input types, limits and per-token costs. */
function OpenClawModelAdvanced({
  model,
  update,
}: {
  model: OpenClawModel;
  update: (patch: Partial<OpenClawModel>) => void;
}) {
  const { t } = useTranslation();
  const updateField = <K extends keyof OpenClawModel>(
    field: K,
    value: OpenClawModel[K],
  ) => update({ [field]: value } as Partial<OpenClawModel>);
  const updateCost = (costField: CostField, value: string) =>
    update(withCost(model, costField, value));

  return (
    <>
      {/* Reasoning, Input Types row */}
      <div className="flex items-center gap-2">
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.reasoning")}
          </label>
          <div className="flex items-center h-9 gap-2">
            <Switch
              checked={model.reasoning ?? false}
              onCheckedChange={(checked) => updateField("reasoning", checked)}
            />
            <span className="text-xs text-muted-foreground">
              {model.reasoning
                ? t("openclaw.reasoningOn")
                : t("openclaw.reasoningOff")}
            </span>
          </div>
        </div>
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.inputTypes")}
          </label>
          {/* "text" is checked by default but can be unchecked —
                            some models genuinely don't support text input, and
                            OpenClaw works fine with an empty or image-only array. */}
          <div className="flex items-center gap-4 h-9">
            {(["text", "image"] as const).map((type) => (
              <label
                key={type}
                className="flex items-center gap-1.5 cursor-pointer select-none"
              >
                <Checkbox
                  checked={(model.input ?? ["text"]).includes(type)}
                  onCheckedChange={(checked) => {
                    const current = model.input ?? ["text"];
                    const next = checked
                      ? [...new Set([...current, type])]
                      : current.filter((v) => v !== type);
                    updateField("input", next);
                  }}
                />
                <span className="text-xs">{type}</span>
              </label>
            ))}
          </div>
        </div>
        <div className="flex-1" />
      </div>

      {/* Context Window and Max Tokens row */}
      <div className="flex items-center gap-2">
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.contextWindow")}
          </label>
          <Input
            type="number"
            value={model.contextWindow ?? ""}
            onChange={(e) =>
              updateField(
                "contextWindow",
                e.target.value ? parseInt(e.target.value) : undefined,
              )
            }
            placeholder="200000"
          />
        </div>
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.maxTokens")}
          </label>
          <Input
            type="number"
            value={model.maxTokens ?? ""}
            onChange={(e) =>
              updateField(
                "maxTokens",
                e.target.value ? parseInt(e.target.value) : undefined,
              )
            }
            placeholder="32000"
          />
        </div>
        <div className="flex-1" />
      </div>

      {/* Cost row */}
      <div className="flex items-center gap-2">
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.inputCost")}
          </label>
          <Input
            type="number"
            step="0.001"
            value={model.cost?.input ?? ""}
            onChange={(e) => updateCost("input", e.target.value)}
            placeholder="3"
          />
        </div>
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.outputCost")}
          </label>
          <Input
            type="number"
            step="0.001"
            value={model.cost?.output ?? ""}
            onChange={(e) => updateCost("output", e.target.value)}
            placeholder="15"
          />
        </div>
        <div className="flex-1" />
      </div>

      {/* Cache Cost row */}
      <div className="flex items-center gap-2">
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.cacheReadCost")}
          </label>
          <Input
            type="number"
            step="0.001"
            value={model.cost?.cacheRead ?? ""}
            onChange={(e) => updateCost("cacheRead", e.target.value)}
            placeholder="0.3"
          />
        </div>
        <div className="flex-1 space-y-1">
          <label className="text-xs text-muted-foreground">
            {t("openclaw.cacheWriteCost")}
          </label>
          <Input
            type="number"
            step="0.001"
            value={model.cost?.cacheWrite ?? ""}
            onChange={(e) => updateCost("cacheWrite", e.target.value)}
            placeholder="3.75"
          />
        </div>
        <div className="flex-1" />
      </div>
      <p className="text-xs text-muted-foreground">
        {t("openclaw.cacheCostHint")}
      </p>
    </>
  );
}

const OPENCLAW_MODEL_LIST: ModelListSchema<OpenClawModel> = {
  title: { key: "openclaw.models" },
  add: { key: "openclaw.addModel" },
  empty: { key: "openclaw.noModels" },
  hint: { key: "openclaw.modelsHint" },
  primary: { key: "openclaw.primaryModel" },
  fallback: { key: "openclaw.fallbackModel" },
  modelId: { key: "openclaw.modelId" },
  modelIdPlaceholder: {
    key: "openclaw.modelIdPlaceholder",
    defaultValue: "claude-3-sonnet",
  },
  modelName: { key: "openclaw.modelName" },
  modelNamePlaceholder: {
    key: "openclaw.modelNamePlaceholder",
    defaultValue: "Claude 3 Sonnet",
  },
  advanced: { key: "openclaw.advancedOptions" },
  createModel: () => ({
    id: "",
    name: "",
    contextWindow: undefined,
    maxTokens: undefined,
    cost: undefined,
    input: ["text"],
  }),
  renderAdvanced: (model, update) => (
    <OpenClawModelAdvanced model={model} update={update} />
  ),
};

interface OpenClawFormFieldsProps {
  // Base URL
  baseUrl: string;
  onBaseUrlChange: (value: string) => void;

  // API Key
  apiKey: string;
  onApiKeyChange: (value: string) => void;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;

  // API Protocol
  api: string;
  onApiChange: (value: string) => void;

  // Models
  models: OpenClawModel[];
  onModelsChange: (models: OpenClawModel[]) => void;

  // User-Agent
  userAgent: boolean;
  onUserAgentChange: (checked: boolean) => void;
}

export function OpenClawFormFields({
  baseUrl,
  onBaseUrlChange,
  apiKey,
  onApiKeyChange,
  category,
  shouldShowApiKeyLink,
  websiteUrl,
  isPartner,
  partnerPromotionKey,
  api,
  onApiChange,
  models,
  onModelsChange,
  userAgent,
  onUserAgentChange,
}: OpenClawFormFieldsProps) {
  const { t } = useTranslation();

  return (
    <>
      {/* API Protocol Selector */}
      <div className="space-y-2">
        <FormLabel htmlFor="openclaw-api">
          {t("openclaw.apiProtocol")}
        </FormLabel>
        <Select value={api} onValueChange={onApiChange}>
          <SelectTrigger id="openclaw-api">
            <SelectValue placeholder={t("openclaw.selectProtocol")} />
          </SelectTrigger>
          <SelectContent>
            {openclawApiProtocols.map((protocol) => (
              <SelectItem key={protocol.value} value={protocol.value}>
                {protocol.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <p className="text-xs text-muted-foreground">
          {t("openclaw.apiProtocolHint")}
        </p>
      </div>

      {/* Base URL */}
      <div className="space-y-2">
        <FormLabel htmlFor="openclaw-baseurl">
          {t("openclaw.baseUrl")}
        </FormLabel>
        <Input
          id="openclaw-baseurl"
          value={baseUrl}
          onChange={(e) => onBaseUrlChange(e.target.value)}
          placeholder="https://api.example.com/v1"
        />
        <p className="text-xs text-muted-foreground">
          {t("openclaw.baseUrlHint")}
        </p>
      </div>

      {/* API Key */}
      <ApiKeySection
        value={apiKey}
        onChange={onApiKeyChange}
        // OpenClaw 的 API key 始终由用户自填，没有 OAuth-only 的免 key 官方供应商，
        // 故不让 official 禁用输入框（与 Hermes 对齐）。
        category={category === "official" ? undefined : category}
        shouldShowLink={shouldShowApiKeyLink}
        websiteUrl={websiteUrl}
        isPartner={isPartner}
        partnerPromotionKey={partnerPromotionKey}
      />

      {/* User-Agent */}
      <div className="flex items-center justify-between">
        <div className="space-y-0.5">
          <FormLabel>{t("openclaw.userAgent")}</FormLabel>
          <p className="text-xs text-muted-foreground">
            {t("openclaw.userAgentHint")}
          </p>
        </div>
        <Switch checked={userAgent} onCheckedChange={onUserAgentChange} />
      </div>

      <ModelListEditor
        schema={OPENCLAW_MODEL_LIST}
        models={models}
        onModelsChange={onModelsChange}
        baseUrl={baseUrl}
        apiKey={apiKey}
      />
    </>
  );
}
