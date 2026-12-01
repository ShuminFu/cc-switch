/**
 * The expanded details of one OpenCode model (CCS-1211): token limits,
 * extra top-level properties and SDK options.
 */
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import type { OpenCodeModel } from "@/types";
import { getModelExtraFields } from "../helpers/opencodeFormUtils";
import { ModelOptionKeyInput } from "./DeferredKeyInputs";
import {
  parseLooseJson,
  renameKey,
  renameModelExtraField,
  withoutKey,
  withoutModelOption,
} from "./opencodeModelEdits";

function OptionList({
  title,
  emptyText,
  entries,
  keyPlaceholder,
  onAdd,
  onKeyChange,
  onValueChange,
  onRemove,
}: {
  title: string;
  emptyText: string;
  entries: Array<[string, string]>;
  keyPlaceholder: string;
  onAdd: () => void;
  onKeyChange: (oldKey: string, newKey: string) => void;
  onValueChange: (key: string, value: string) => void;
  onRemove: (key: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between">
        <span className="text-xs font-medium text-muted-foreground">
          {title}
        </span>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={onAdd}
          className="h-6 px-2 gap-1"
        >
          <Plus className="h-3 w-3" />
        </Button>
      </div>
      {entries.length === 0 ? (
        <p className="text-xs text-muted-foreground py-1">{emptyText}</p>
      ) : (
        entries.map(([key, value]) => (
          <div key={key} className="flex items-center gap-2">
            <ModelOptionKeyInput
              optionKey={key}
              onChange={(newKey) => onKeyChange(key, newKey)}
              placeholder={keyPlaceholder}
            />
            <Input
              value={value}
              onChange={(e) => onValueChange(key, e.target.value)}
              placeholder={t("opencode.modelOptionValuePlaceholder")}
              className="flex-1"
            />
            <Button
              aria-label={t("common.delete")}
              type="button"
              variant="ghost"
              size="icon"
              onClick={() => onRemove(key)}
              className="h-9 w-9 text-muted-foreground hover:text-destructive"
            >
              <Trash2 className="h-4 w-4" />
            </Button>
          </div>
        ))
      )}
    </div>
  );
}

function LimitInput({
  id,
  label,
  value,
  placeholder,
  onChange,
}: {
  id: string;
  label: ReactNode;
  value: number | undefined;
  placeholder: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="space-y-1">
      <FormLabel htmlFor={id} className="text-xs text-muted-foreground">
        {label}
      </FormLabel>
      <Input
        id={id}
        type="number"
        min={0}
        step={1}
        value={value ?? ""}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
      />
    </div>
  );
}

export function OpenCodeModelDetails({
  modelKey,
  model,
  onModelChange,
  onLimitChange,
}: {
  modelKey: string;
  model: OpenCodeModel;
  onModelChange: (model: OpenCodeModel) => void;
  onLimitChange: (limitKey: "context" | "output", value: string) => void;
}) {
  const { t } = useTranslation();
  const options = model.options || {};
  return (
    <div className="ml-9 pl-4 border-l-2 border-muted space-y-3">
      <div className="space-y-2">
        <span className="text-xs font-medium text-muted-foreground">
          {t("opencode.modelLimits")}
        </span>
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
          <LimitInput
            id={`opencode-${modelKey}-limit-context`}
            label={t("opencode.limitContext")}
            value={model.limit?.context}
            placeholder="1048576"
            onChange={(value) => onLimitChange("context", value)}
          />
          <LimitInput
            id={`opencode-${modelKey}-limit-output`}
            label={t("opencode.limitOutput")}
            value={model.limit?.output}
            placeholder="131072"
            onChange={(value) => onLimitChange("output", value)}
          />
        </div>
      </div>

      <OptionList
        title={t("opencode.modelExtraFields")}
        emptyText={t("opencode.noModelExtraFields")}
        entries={Object.entries(getModelExtraFields(model))}
        keyPlaceholder={t("opencode.modelExtraFieldKeyPlaceholder")}
        onAdd={() => onModelChange({ ...model, [`option-${Date.now()}`]: "" })}
        onKeyChange={(oldKey, newKey) => {
          const next = renameModelExtraField(model, oldKey, newKey);
          if (next) onModelChange(next);
        }}
        onValueChange={(key, value) =>
          onModelChange({ ...model, [key]: parseLooseJson(value) })
        }
        onRemove={(key) =>
          onModelChange(
            withoutKey(
              model as unknown as Record<string, unknown>,
              key,
            ) as unknown as OpenCodeModel,
          )
        }
      />

      <OptionList
        title={t("opencode.sdkOptions")}
        emptyText={t("opencode.noModelOptions")}
        entries={Object.entries(options).map(([k, v]) => [
          k,
          typeof v === "string" ? v : JSON.stringify(v),
        ])}
        keyPlaceholder={t("opencode.modelOptionKeyPlaceholder")}
        onAdd={() =>
          onModelChange({
            ...model,
            options: { ...model.options, [`option-${Date.now()}`]: "" },
          })
        }
        onKeyChange={(oldKey, newKey) => {
          if (!newKey.trim() || oldKey === newKey) return;
          onModelChange({
            ...model,
            options: renameKey(options, oldKey, newKey),
          });
        }}
        onValueChange={(key, value) =>
          onModelChange({
            ...model,
            options: { ...model.options, [key]: parseLooseJson(value) },
          })
        }
        onRemove={(key) => onModelChange(withoutModelOption(model, key))}
      />
    </div>
  );
}
