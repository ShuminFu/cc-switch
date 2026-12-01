/**
 * One agent / category row of the OMO form (CCS-1211): its label, model and
 * variant pickers, the advanced-JSON toggle and editor, and for custom rows
 * a delete button.
 */
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { HelpCircle, Settings, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import { ModelCombobox, VariantSelect } from "./OmoModelPickers";
import {
  ADVANCED_PLACEHOLDER,
  type BuiltinModelDef,
  type ModelOption,
} from "./omoModelStore";

export function BuiltinRowLabel({ def }: { def: BuiltinModelDef }) {
  const { t } = useTranslation();
  return (
    <div className="w-32 shrink-0">
      <div className="flex items-center gap-1 text-sm font-medium">
        {def.display}
        <span className="relative inline-flex group/tip">
          <HelpCircle className="h-3.5 w-3.5 text-muted-foreground/60 hover:text-muted-foreground cursor-help shrink-0" />
          <span className="invisible opacity-0 group-hover/tip:visible group-hover/tip:opacity-100 transition-opacity duration-150 absolute left-0 top-full mt-1 z-50 w-[260px] rounded-md bg-popover text-popover-foreground border border-border shadow-md px-3 py-2 text-xs leading-relaxed font-normal pointer-events-none">
            {t(def.tooltipKey)}
          </span>
        </span>
      </div>
      <div className="text-xs text-muted-foreground truncate">
        {t(def.descKey)}
      </div>
    </div>
  );
}

export interface OmoModelRowProps {
  label: ReactNode;
  model: string;
  variant: string;
  recommended?: string;
  modelOptions: ModelOption[];
  modelVariantsMap: Record<string, string[]>;
  onModelChange: (value: string) => void;
  onVariantChange: (value: string) => void;
  /** Advanced fields of the stored entry, as JSON ("" when none). */
  advStr: string;
  isExpanded: boolean;
  onToggleAdvanced: () => void;
  /** Whether the advanced editor may open (custom rows need a key first). */
  canEditAdvanced?: boolean;
  draftValue: string;
  onDraftChange: (value: string) => void;
  /** Applies the advanced JSON; false when it is not a JSON object. */
  onAdvancedCommit: (rawJson: string) => boolean;
  showHint?: boolean;
  onDelete?: () => void;
}

export function OmoModelRow({
  label,
  model,
  variant,
  recommended,
  modelOptions,
  modelVariantsMap,
  onModelChange,
  onVariantChange,
  advStr,
  isExpanded,
  onToggleAdvanced,
  canEditAdvanced = true,
  draftValue,
  onDraftChange,
  onAdvancedCommit,
  showHint,
  onDelete,
}: OmoModelRowProps) {
  const { t } = useTranslation();
  return (
    <div className="border-b border-border/30 last:border-b-0">
      <div className="flex items-center gap-2 py-1.5">
        {label}
        <ModelCombobox
          value={model}
          modelOptions={modelOptions}
          recommended={recommended}
          onChange={onModelChange}
        />
        <VariantSelect
          currentModel={model}
          currentVariant={variant}
          modelVariantsMap={modelVariantsMap}
          onChange={onVariantChange}
        />
        <Button
          type="button"
          variant={isExpanded ? "secondary" : "ghost"}
          size="icon"
          className={cn("h-7 w-7 shrink-0", advStr && "text-primary")}
          onClick={onToggleAdvanced}
          title={t("omo.advancedLabel")}
        >
          <Settings className="h-3.5 w-3.5" />
        </Button>
        {onDelete && (
          <Button
            aria-label={t("common.delete")}
            type="button"
            variant="ghost"
            size="icon"
            className="h-7 w-7 shrink-0 text-destructive"
            onClick={onDelete}
          >
            <Trash2 className="h-3.5 w-3.5" />
          </Button>
        )}
      </div>
      {isExpanded && canEditAdvanced && (
        <div className="pb-2 pl-2 pr-2">
          <Textarea
            value={draftValue}
            onChange={(e) => onDraftChange(e.target.value)}
            onBlur={(e) => {
              if (!onAdvancedCommit(e.target.value)) {
                toast.error(t("omo.advancedJsonInvalid"));
              }
            }}
            placeholder={ADVANCED_PLACEHOLDER}
            className="font-mono text-xs min-h-[130px] py-3"
          />
          {showHint && (
            <p className="text-[10px] text-muted-foreground mt-1">
              {t("omo.advancedJsonHint")}
            </p>
          )}
        </div>
      )}
    </div>
  );
}
