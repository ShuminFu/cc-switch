import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { Plus, Trash2, ChevronRight } from "lucide-react";
import { cn } from "@/lib/utils";
import { ExtraOptionKeyInput } from "./OpenCodeKeyInputs";
import { useTranslation } from "react-i18next";
import type {
  UseOpenCodeFormFieldsStateResult,
  OpenCodeFormFieldsProps,
} from "./useOpenCodeFormFieldsState";

type OpenCodeExtraOptionsProps = Pick<
  UseOpenCodeFormFieldsStateResult,
  | "extraOptionsOpen"
  | "setExtraOptionsOpen"
  | "handleAddExtraOption"
  | "handleRemoveExtraOption"
  | "handleExtraOptionKeyChange"
  | "handleExtraOptionValueChange"
> &
  Pick<OpenCodeFormFieldsProps, "extraOptions">;

/** REF-26: presentational part of `OpenCodeFormFields`. */
export function OpenCodeExtraOptions({
  extraOptionsOpen,
  setExtraOptionsOpen,
  handleAddExtraOption,
  handleRemoveExtraOption,
  handleExtraOptionKeyChange,
  handleExtraOptionValueChange,
  extraOptions,
}: OpenCodeExtraOptionsProps) {
  const { t } = useTranslation();
  return (
    <>
      {/* Extra Options Editor */}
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
                  {t("opencode.extraOptions")}
                </span>
                <span className="block text-xs text-muted-foreground">
                  {t("opencode.extraOptionsHint")}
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
            {t("opencode.addExtraOption")}
          </Button>
        </div>

        <CollapsibleContent className="max-w-3xl space-y-2">
          {Object.keys(extraOptions).length === 0 ? (
            <p className="text-sm text-muted-foreground py-1">
              {t("opencode.noExtraOptions")}
            </p>
          ) : (
            <div className="space-y-2">
              <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
                <span className="flex-1">{t("opencode.extraOptionKey")}</span>
                <span className="flex-1">{t("opencode.extraOptionValue")}</span>
                <span className="w-9" />
              </div>
              {Object.entries(extraOptions).map(([key, value]) => (
                <div key={key} className="flex items-center gap-2">
                  <ExtraOptionKeyInput
                    optionKey={key}
                    onChange={(newKey) =>
                      handleExtraOptionKeyChange(key, newKey)
                    }
                    placeholder={t("opencode.extraOptionKeyPlaceholder")}
                  />
                  <Input
                    aria-label={t("a11y.valueFor", { name: key })}
                    value={value}
                    onChange={(e) =>
                      handleExtraOptionValueChange(key, e.target.value)
                    }
                    placeholder={t("opencode.extraOptionValuePlaceholder")}
                    className="flex-1"
                  />
                  <Button
                    aria-label={t("a11y.delete")}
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
    </>
  );
}
