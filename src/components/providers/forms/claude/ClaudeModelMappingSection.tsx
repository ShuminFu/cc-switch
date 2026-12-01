/**
 * Model mapping of the Claude form (CCS-1211): one row per model role
 * (display name, request model, 1M-context flag), "quick set", "fetch
 * models" and the fallback model.
 */
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Download, Loader2, Wand2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import {
  hasClaudeOneMMarker,
  setClaudeOneMMarker,
  stripClaudeOneMMarker,
  type ClaudeModelEnvField,
} from "../hooks/useModelState";
import { ClaudeModelInput } from "./ClaudeModelInput";
import type { ClaudeModelSource } from "./useClaudeModelFetch";

export interface ClaudeModelValues {
  claudeModel: string;
  defaultHaikuModel: string;
  defaultHaikuModelName: string;
  defaultSonnetModel: string;
  defaultSonnetModelName: string;
  defaultOpusModel: string;
  defaultOpusModelName: string;
  defaultFableModel: string;
  defaultFableModelName: string;
  subagentModel: string;
}

export type ModelRoleRow = {
  role: "sonnet" | "opus" | "fable" | "haiku" | "subagent";
  labelKey: string;
  model: string;
  displayName?: string;
  modelField: ClaudeModelEnvField;
  displayNameField?: ClaudeModelEnvField;
  inputId: string;
  supportsOneM: boolean;
};

export function buildModelRoleRows(v: ClaudeModelValues): ModelRoleRow[] {
  return [
    {
      role: "sonnet",
      labelKey: "providerForm.modelRoleSonnet",
      model: v.defaultSonnetModel,
      displayName: v.defaultSonnetModelName,
      modelField: "ANTHROPIC_DEFAULT_SONNET_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
      inputId: "claudeDefaultSonnetModel",
      supportsOneM: true,
    },
    {
      role: "opus",
      labelKey: "providerForm.modelRoleOpus",
      model: v.defaultOpusModel,
      displayName: v.defaultOpusModelName,
      modelField: "ANTHROPIC_DEFAULT_OPUS_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
      inputId: "claudeDefaultOpusModel",
      supportsOneM: true,
    },
    {
      role: "fable",
      labelKey: "providerForm.modelRoleFable",
      model: v.defaultFableModel,
      displayName: v.defaultFableModelName,
      modelField: "ANTHROPIC_DEFAULT_FABLE_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
      inputId: "claudeDefaultFableModel",
      supportsOneM: true,
    },
    {
      role: "haiku",
      labelKey: "providerForm.modelRoleHaiku",
      model: v.defaultHaikuModel,
      displayName: v.defaultHaikuModelName,
      modelField: "ANTHROPIC_DEFAULT_HAIKU_MODEL",
      displayNameField: "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
      inputId: "claudeDefaultHaikuModel",
      supportsOneM: false,
    },
    {
      role: "subagent",
      labelKey: "providerForm.modelRoleSubagent",
      model: v.subagentModel,
      modelField: "CLAUDE_CODE_SUBAGENT_MODEL",
      inputId: "claudeCodeSubagentModel",
      supportsOneM: true,
    },
  ];
}

/**
 * The env writes for a role's new request model. The display name follows
 * the model while it is empty or still equal to the old model.
 */
export function roleModelWrites(
  row: ModelRoleRow,
  value: string,
): Array<[ClaudeModelEnvField, string]> {
  const oldModelBase = stripClaudeOneMMarker(row.model).trim();
  const normalizedValue = row.supportsOneM
    ? value
    : stripClaudeOneMMarker(value);
  const nextModelBase = stripClaudeOneMMarker(normalizedValue).trim();
  const displayName = row.displayName?.trim() ?? "";
  const writes: Array<[ClaudeModelEnvField, string]> = [
    [row.modelField, normalizedValue],
  ];
  if (row.displayNameField && (!displayName || displayName === oldModelBase)) {
    writes.push([row.displayNameField, nextModelBase]);
  }
  return writes;
}

export function ClaudeModelMappingSection({
  values,
  onModelChange,
  source,
  onFetchModels,
}: {
  values: ClaudeModelValues;
  onModelChange: (field: ClaudeModelEnvField, value: string) => void;
  source: ClaudeModelSource;
  onFetchModels: () => void;
}) {
  const { t } = useTranslation();
  const rows = buildModelRoleRows(values);
  const { claudeModel } = values;
  const fallbackUsesOneM = hasClaudeOneMMarker(claudeModel);
  const firstModel =
    claudeModel ||
    values.defaultSonnetModel ||
    values.defaultOpusModel ||
    values.defaultFableModel ||
    values.defaultHaikuModel ||
    values.subagentModel;

  const applyRoleModel = (row: ModelRoleRow, value: string) => {
    for (const [field, next] of roleModelWrites(row, value)) {
      onModelChange(field, next);
    }
  };

  const handleQuickSet = () => {
    if (!firstModel) return;
    for (const row of rows) {
      const roleValue = row.supportsOneM
        ? firstModel
        : stripClaudeOneMMarker(firstModel);
      onModelChange(row.modelField, roleValue);
      if (row.displayNameField) {
        onModelChange(row.displayNameField, stripClaudeOneMMarker(roleValue));
      }
    }
    toast.success(t("providerForm.quickSetSuccess"));
  };

  return (
    <>
      <div className="space-y-1 pt-2 border-t">
        <div className="flex items-center justify-between">
          <FormLabel>{t("providerForm.modelMappingLabel")}</FormLabel>
          <div className="flex gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={handleQuickSet}
              disabled={!firstModel}
              className="h-7 gap-1"
            >
              <Wand2 className="h-3.5 w-3.5" />
              {t("providerForm.quickSetModels")}
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={onFetchModels}
              disabled={source.loading}
              className="h-7 gap-1"
            >
              {source.loading ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              {t("providerForm.fetchModels")}
            </Button>
          </div>
        </div>
        <p className="text-xs text-muted-foreground">
          {t("providerForm.modelMappingHint")}
        </p>
      </div>

      <div className="space-y-3">
        <div className="hidden grid-cols-[120px_1fr_minmax(0,1fr)_104px] gap-2 px-1 text-xs font-medium text-muted-foreground md:grid">
          <span>{t("providerForm.modelRoleLabel")}</span>
          <span>{t("providerForm.modelDisplayNameLabel")}</span>
          <span>{t("providerForm.requestModelLabel")}</span>
          <span>{t("providerForm.modelOneMHeader")}</span>
        </div>

        {rows.map((row) => {
          const modelBase = stripClaudeOneMMarker(row.model);
          const usesOneM = row.supportsOneM && hasClaudeOneMMarker(row.model);
          const displayNameField = row.displayNameField;
          return (
            <div
              key={row.role}
              className="grid grid-cols-1 gap-2 md:grid-cols-[120px_1fr_minmax(0,1fr)_104px]"
            >
              <div className="flex h-9 items-center rounded-md border border-input bg-muted px-3 text-sm font-medium text-muted-foreground">
                {t(row.labelKey)}
              </div>
              {displayNameField ? (
                <Input
                  value={row.displayName ?? ""}
                  onChange={(event) =>
                    onModelChange(displayNameField, event.target.value)
                  }
                  placeholder={
                    modelBase || t("providerForm.modelDisplayNamePlaceholder")
                  }
                  autoComplete="off"
                />
              ) : (
                <div className="flex h-9 items-center rounded-md border border-input bg-muted px-3 text-sm text-muted-foreground">
                  {t("providerForm.modelNoDisplayName")}
                </div>
              )}
              <ClaudeModelInput
                id={row.inputId}
                value={modelBase}
                placeholder={t("providerForm.modelPlaceholder")}
                source={source}
                onChange={(value) =>
                  applyRoleModel(
                    row,
                    row.supportsOneM
                      ? setClaudeOneMMarker(value, usesOneM)
                      : stripClaudeOneMMarker(value),
                  )
                }
              />
              {row.supportsOneM && (
                <label className="flex h-9 items-center gap-2 text-sm text-muted-foreground">
                  <Checkbox
                    checked={usesOneM}
                    onCheckedChange={(checked) =>
                      applyRoleModel(
                        row,
                        setClaudeOneMMarker(row.model, checked === true),
                      )
                    }
                  />
                  {t("providerForm.modelOneMLabel")}
                </label>
              )}
            </div>
          );
        })}
      </div>

      <div className="space-y-2 border-t pt-4">
        <FormLabel htmlFor="claudeModel">
          {t("providerForm.fallbackModelLabel")}
        </FormLabel>
        <div className="grid grid-cols-1 gap-2 md:grid-cols-[1fr_minmax(0,104px)]">
          <ClaudeModelInput
            id="claudeModel"
            value={stripClaudeOneMMarker(claudeModel)}
            placeholder={t("providerForm.modelPlaceholder")}
            source={source}
            onChange={(value) =>
              onModelChange(
                "ANTHROPIC_MODEL",
                setClaudeOneMMarker(value, fallbackUsesOneM),
              )
            }
          />
          <label className="flex h-9 items-center gap-2 text-sm text-muted-foreground">
            <Checkbox
              checked={fallbackUsesOneM}
              onCheckedChange={(checked) => {
                const base = stripClaudeOneMMarker(claudeModel).trim();
                if (!base) return;
                onModelChange(
                  "ANTHROPIC_MODEL",
                  setClaudeOneMMarker(base, checked === true),
                );
              }}
            />
            {t("providerForm.modelOneMLabel")}
          </label>
        </div>
        <p className="text-xs text-muted-foreground">
          {t("providerForm.fallbackModelHint")}
        </p>
      </div>
    </>
  );
}
