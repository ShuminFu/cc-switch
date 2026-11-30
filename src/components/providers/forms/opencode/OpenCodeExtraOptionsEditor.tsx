import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { Plus, Trash2, ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import { OPENCODE_EXTRA_OPTION_DRAFT_PREFIX } from "../helpers/opencodeFormUtils";
import { ExtraOptionKeyInput } from "./OpenCodeKeyInputs";

interface OpenCodeExtraOptionsEditorProps {
  extraOptions: Record<string, string>;
  onExtraOptionsChange: (options: Record<string, string>) => void;
}

/** Collapsible editor for extra SDK `options` key/value pairs. */
export function OpenCodeExtraOptionsEditor({
  extraOptions,
  onExtraOptionsChange,
}: OpenCodeExtraOptionsEditorProps) {
  const { t } = useTranslation();
  const [extraOptionsOpen, setExtraOptionsOpen] = useState(
    () => Object.keys(extraOptions).length > 0,
  );

  useEffect(() => {
    if (Object.keys(extraOptions).length > 0) {
      setExtraOptionsOpen(true);
    }
  }, [extraOptions]);

  // Extra Options handlers
  const handleAddExtraOption = () => {
    const newKey = `${OPENCODE_EXTRA_OPTION_DRAFT_PREFIX}${Date.now()}`;
    onExtraOptionsChange({
      ...extraOptions,
      [newKey]: "",
    });
  };

  const handleRemoveExtraOption = (key: string) => {
    const newOptions = { ...extraOptions };
    delete newOptions[key];
    onExtraOptionsChange(newOptions);
  };

  const handleExtraOptionKeyChange = (oldKey: string, newKey: string) => {
    if (oldKey === newKey) return;
    const newOptions: Record<string, string> = {};
    for (const [k, v] of Object.entries(extraOptions)) {
      if (k === oldKey) {
        newOptions[newKey.trim() || oldKey] = v;
      } else {
        newOptions[k] = v;
      }
    }
    onExtraOptionsChange(newOptions);
  };

  const handleExtraOptionValueChange = (key: string, value: string) => {
    onExtraOptionsChange({
      ...extraOptions,
      [key]: value,
    });
  };

  return (
    <Collapsible
      open={extraOptionsOpen}
      onOpenChange={setExtraOptionsOpen}
      className="space-y-2 border-l border-border-default pl-3"
    >
      <div className="flex items-start justify-between gap-3">
        <CollapsibleTrigger asChild>
          <button
            type="button"
            className="flex min-w-0 max-w-3xl flex-1 items-start gap-2 text-left"
          >
            <ChevronRight
              className={cn(
                "mt-0.5 h-4 w-4 shrink-0 text-muted-foreground transition-transform",
                extraOptionsOpen && "rotate-90",
              )}
            />
            <span className="space-y-1">
              <span className="block text-sm font-medium text-foreground">
                {t("opencode.extraOptions", {
                  defaultValue: "Extra SDK Options",
                })}
              </span>
              <span className="block text-xs text-muted-foreground">
                {t("opencode.extraOptionsHint", {
                  defaultValue:
                    "Advanced SDK options not exposed by the structured fields.",
                })}
              </span>
            </span>
          </button>
        </CollapsibleTrigger>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => {
            setExtraOptionsOpen(true);
            handleAddExtraOption();
          }}
          className="h-7 gap-1"
        >
          <Plus className="h-3.5 w-3.5" />
          {t("opencode.addExtraOption", { defaultValue: "Add" })}
        </Button>
      </div>

      <CollapsibleContent className="max-w-3xl space-y-2">
        {Object.keys(extraOptions).length === 0 ? (
          <p className="text-sm text-muted-foreground py-1">
            {t("opencode.noExtraOptions", {
              defaultValue: "No extra SDK options configured",
            })}
          </p>
        ) : (
          <div className="space-y-2">
            <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
              <span className="flex-1">
                {t("opencode.extraOptionKey", { defaultValue: "Key" })}
              </span>
              <span className="flex-1">
                {t("opencode.extraOptionValue", { defaultValue: "Value" })}
              </span>
              <span className="w-9" />
            </div>
            {Object.entries(extraOptions).map(([key, value]) => (
              <div key={key} className="flex items-center gap-2">
                <ExtraOptionKeyInput
                  optionKey={key}
                  onChange={(newKey) => handleExtraOptionKeyChange(key, newKey)}
                  placeholder={t("opencode.extraOptionKeyPlaceholder", {
                    defaultValue: "timeout",
                  })}
                />
                <Input
                  value={value}
                  onChange={(e) =>
                    handleExtraOptionValueChange(key, e.target.value)
                  }
                  placeholder={t("opencode.extraOptionValuePlaceholder", {
                    defaultValue: "600000",
                  })}
                  className="flex-1"
                />
                <Button
                  aria-label={t("common.delete")}
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => handleRemoveExtraOption(key)}
                  className="h-9 w-9 text-muted-foreground hover:text-destructive"
                >
                  <Trash2 className="h-4 w-4" />
                </Button>
              </div>
            ))}
          </div>
        )}
      </CollapsibleContent>
    </Collapsible>
  );
}
