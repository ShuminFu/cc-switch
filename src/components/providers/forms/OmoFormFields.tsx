import { useTranslation } from "react-i18next";
import { FolderInput, Loader2, Wand2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { OMO_BUILTIN_CATEGORIES } from "@/types/omo";
import { DeferredKeyInput } from "./omo/OmoModelPickers";
import { BuiltinRowLabel, OmoModelRow } from "./omo/OmoModelRow";
import {
  OmoCustomAddButton,
  OmoCustomDivider,
  OmoSection,
} from "./omo/OmoSection";
import {
  getAdvancedStr,
  withAdvanced,
  withModel,
  withVariant,
  type AdvancedScope,
  type BuiltinModelDef,
  type CustomModelItem,
  type OmoStore,
} from "./omo/omoModelStore";
import { useOmoFormState } from "./omo/useOmoFormState";

export {
  mergeCustomModelsIntoStore,
  type CustomModelItem,
} from "./omo/omoModelStore";

interface OmoFormFieldsProps {
  modelOptions: Array<{ value: string; label: string }>;
  modelVariantsMap?: Record<string, string[]>;
  presetMetaMap?: Record<
    string,
    {
      options?: Record<string, unknown>;
      limit?: { context?: number; output?: number };
    }
  >;
  agents: OmoStore;
  onAgentsChange: (agents: OmoStore) => void;
  categories?: OmoStore;
  onCategoriesChange?: (categories: OmoStore) => void;
  otherFieldsStr: string;
  onOtherFieldsStrChange: (value: string) => void;
  isSlim?: boolean;
}

export function OmoFormFields({
  modelOptions,
  modelVariantsMap = {},
  presetMetaMap: _presetMetaMap = {},
  agents,
  onAgentsChange,
  categories = {},
  onCategoriesChange,
  otherFieldsStr,
  onOtherFieldsStrChange,
  isSlim = false,
}: OmoFormFieldsProps) {
  const { t } = useTranslation();
  const state = useOmoFormState({
    modelOptions,
    modelVariantsMap,
    agents,
    onAgentsChange,
    categories,
    onCategoriesChange,
    onOtherFieldsStrChange,
    isSlim,
  });
  const { editors, open, toggleSection, customAgents, customCategories } =
    state;

  const mainAgents = state.builtinAgentDefs.filter((a) => a.group === "main");
  const subAgents = state.builtinAgentDefs.filter((a) => a.group === "sub");

  /** Props shared by every row that edits `configKey` of the scope's store. */
  const rowProps = (
    scope: AdvancedScope,
    rowKey: string,
    configKey: string,
  ) => {
    const { store, setStore } = state.scope(scope);
    const advStr = configKey ? getAdvancedStr(store[configKey]) : "";
    const apply = (next: OmoStore | null) => {
      if (next) setStore(next);
    };
    return {
      modelOptions,
      modelVariantsMap,
      variant:
        configKey && typeof store[configKey]?.variant === "string"
          ? (store[configKey]?.variant as string) || ""
          : "",
      onVariantChange: (value: string) => {
        if (configKey) apply(withVariant(store, configKey, value));
      },
      advStr,
      isExpanded: editors.expanded[scope][rowKey] ?? false,
      onToggleAdvanced: () => editors.toggle(scope, rowKey, advStr),
      draftValue: editors.drafts[scope][rowKey] ?? advStr,
      onDraftChange: (value: string) => editors.setDraft(scope, rowKey, value),
      onAdvancedCommit: (raw: string) => {
        const next = withAdvanced(store, configKey, raw);
        apply(next);
        return next !== null;
      },
    };
  };

  const renderBuiltinRow = (scope: AdvancedScope, def: BuiltinModelDef) => {
    const { store, setStore } = state.scope(scope);
    return (
      <OmoModelRow
        key={def.key}
        {...rowProps(scope, def.key, def.key)}
        label={<BuiltinRowLabel def={def} />}
        model={(store[def.key]?.model as string) || ""}
        recommended={def.recommended}
        onModelChange={(value) => {
          const next = withModel(store, def.key, value, modelVariantsMap);
          if (next) setStore(next);
        }}
        showHint
      />
    );
  };

  const renderCustomRow = (
    scope: AdvancedScope,
    item: CustomModelItem,
    index: number,
  ) => {
    const { customs, commitCustoms } = state.scope(scope);
    const isAgent = scope === "agent";
    const rowKey =
      item.key || `${isAgent ? "__custom_agent_" : "__custom_cat_"}${index}`;
    const updateCustom = (patch: Partial<CustomModelItem>) => {
      const next = [...customs];
      next[index] = { ...next[index], ...patch };
      commitCustoms(next);
    };
    return (
      <OmoModelRow
        key={`${isAgent ? "custom-agent" : "custom-cat"}-${index}`}
        {...rowProps(scope, rowKey, item.key)}
        label={
          <DeferredKeyInput
            value={item.key}
            onCommit={(value) => updateCustom({ key: value })}
            placeholder={
              isAgent
                ? t("omo.agentKeyPlaceholder")
                : t("omo.categoryKeyPlaceholder")
            }
            className="w-32 shrink-0 h-8 text-sm text-primary"
          />
        }
        model={item.model}
        onModelChange={(value) => updateCustom({ model: value })}
        canEditAdvanced={Boolean(item.key)}
        onDelete={() => {
          commitCustoms(customs.filter((_, idx) => idx !== index));
          editors.removeDraft(scope, rowKey);
        }}
      />
    );
  };

  const trimmedOther = otherFieldsStr.trim();

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between">
        <Label className="text-sm font-semibold">
          {t("omo.modelConfiguration")}
        </Label>
        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 text-xs"
            disabled={state.importPending}
            onClick={state.handleImportFromLocal}
          >
            {state.importPending ? (
              <Loader2 className="h-3.5 w-3.5 mr-1 animate-spin" />
            ) : (
              <FolderInput className="h-3.5 w-3.5 mr-1" />
            )}
            {t("omo.importLocal")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 text-xs"
            onClick={state.handleFillAllRecommended}
          >
            <Wand2 className="h-3.5 w-3.5 mr-1" />
            {t("omo.fillRecommended")}
          </Button>
        </div>
      </div>

      <div className="text-xs text-muted-foreground">
        {t("omo.configSummary", {
          agents: Object.keys(agents).length,
          categories: isSlim ? 0 : Object.keys(categories).length,
        })}
        <span className="ml-1">
          · {t("omo.enabledModelsCount", { count: modelOptions.length })}
        </span>
        {state.localFilePath && (
          <span className="ml-1 text-primary/70">
            · {t("omo.source")}{" "}
            <span className="font-mono text-[10px]">
              {state.localFilePath.replace(/^.*\//, "")}
            </span>
          </span>
        )}
      </div>

      <OmoSection
        title={t("omo.mainAgents")}
        isOpen={open.main}
        onToggle={() => toggleSection("main")}
        badge={`${mainAgents.length}`}
      >
        {mainAgents.map((def) => renderBuiltinRow("agent", def))}
      </OmoSection>

      <OmoSection
        title={t("omo.subAgents")}
        isOpen={open.sub}
        onToggle={() => toggleSection("sub")}
        badge={`${subAgents.length + customAgents.length}`}
        action={
          <OmoCustomAddButton
            onClick={() => state.scope("agent").addCustom()}
          />
        }
      >
        {subAgents.map((def) => renderBuiltinRow("agent", def))}
        {customAgents.length > 0 && (
          <>
            <OmoCustomDivider label={t("omo.customAgents")} />
            {customAgents.map((a, i) => renderCustomRow("agent", a, i))}
          </>
        )}
      </OmoSection>

      {!isSlim && (
        <OmoSection
          title={t("omo.categories")}
          isOpen={open.categories}
          onToggle={() => toggleSection("categories")}
          badge={`${OMO_BUILTIN_CATEGORIES.length + customCategories.length}`}
          action={
            <OmoCustomAddButton
              onClick={() => state.scope("category").addCustom()}
            />
          }
        >
          {OMO_BUILTIN_CATEGORIES.map((def) =>
            renderBuiltinRow("category", def),
          )}
          {customCategories.length > 0 && (
            <>
              <OmoCustomDivider label={t("omo.customCategories")} />
              {customCategories.map((c, i) =>
                renderCustomRow("category", c, i),
              )}
            </>
          )}
        </OmoSection>
      )}

      <OmoSection
        title={t("omo.otherFieldsJson")}
        isOpen={open.other}
        onToggle={() => toggleSection("other")}
        badge={
          !open.other && trimmedOther ? (
            <Badge
              variant="secondary"
              className="text-[10px] h-5 font-mono max-w-[200px] truncate"
            >
              {trimmedOther.slice(0, 40)}
              {trimmedOther.length > 40 ? "..." : ""}
            </Badge>
          ) : undefined
        }
        maxHeightClass="max-h-[500px]"
      >
        <Textarea
          value={otherFieldsStr}
          onChange={(e) => onOtherFieldsStrChange(e.target.value)}
          placeholder='{ "custom_key": "value" }'
          className="font-mono text-xs min-h-[60px]"
        />
        {isSlim && (
          <p className="mt-1 text-[10px] text-muted-foreground">
            {t("omo.slimOtherFieldsHint")}
          </p>
        )}
      </OmoSection>
    </div>
  );
}
