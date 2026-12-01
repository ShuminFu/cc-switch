/**
 * The headers and extra-options editors of the OpenCode form (CCS-1211).
 */
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { cn } from "@/lib/utils";
import {
  OPENCODE_EXTRA_OPTION_DRAFT_PREFIX,
  OPENCODE_HEADER_DRAFT_PREFIX,
} from "../helpers/opencodeFormUtils";
import { ExtraOptionKeyInput } from "./DeferredKeyInputs";
import { renameHeader, renameKey, withoutKey } from "./opencodeModelEdits";

type StringRecord = Record<string, string>;

function KeyValueRows({
  entries,
  keyLabel,
  valueLabel,
  keyPlaceholder,
  valuePlaceholder,
  removeLabel,
  placeholderPrefixes,
  onKeyChange,
  onValueChange,
  onRemove,
}: {
  entries: StringRecord;
  keyLabel: string;
  valueLabel: string;
  keyPlaceholder: string;
  valuePlaceholder: string;
  removeLabel: string;
  placeholderPrefixes?: string[];
  onKeyChange: (oldKey: string, newKey: string) => boolean | void;
  onValueChange: (key: string, value: string) => void;
  onRemove: (key: string) => void;
}) {
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
        <span className="flex-1">{keyLabel}</span>
        <span className="flex-1">{valueLabel}</span>
        <span className="w-9" />
      </div>
      {Object.entries(entries).map(([key, value]) => (
        <div key={key} className="flex items-center gap-2">
          <ExtraOptionKeyInput
            optionKey={key}
            onChange={(newKey) => onKeyChange(key, newKey)}
            placeholder={keyPlaceholder}
            placeholderPrefixes={placeholderPrefixes}
          />
          <Input
            value={value}
            onChange={(e) => onValueChange(key, e.target.value)}
            placeholder={valuePlaceholder}
            className="flex-1"
          />
          <Button
            type="button"
            variant="ghost"
            size="icon"
            onClick={() => onRemove(key)}
            aria-label={removeLabel}
            className="h-9 w-9 text-muted-foreground hover:text-destructive"
          >
            <Trash2 className="h-4 w-4" />
          </Button>
        </div>
      ))}
    </div>
  );
}

/** Custom request headers; names are unique case-insensitively. */
export function OpenCodeHeadersSection({
  headers,
  onHeadersChange,
}: {
  headers: StringRecord;
  onHeadersChange: (headers: StringRecord) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2 border-l border-border-default pl-3">
      <div className="flex items-start justify-between gap-3">
        <div className="max-w-3xl space-y-1">
          <FormLabel>{t("opencode.headers")}</FormLabel>
          <p className="text-xs text-muted-foreground">
            {t("opencode.headersHint")}
          </p>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() =>
            onHeadersChange({
              ...headers,
              [`${OPENCODE_HEADER_DRAFT_PREFIX}${Date.now()}`]: "",
            })
          }
          aria-label={t("opencode.addHeader")}
          className="h-7 gap-1"
        >
          <Plus className="h-3.5 w-3.5" />
          {t("opencode.addHeader")}
        </Button>
      </div>

      <div className="max-w-3xl">
        {Object.keys(headers).length === 0 ? (
          <p className="text-sm text-muted-foreground py-1">
            {t("opencode.noHeaders")}
          </p>
        ) : (
          <KeyValueRows
            entries={headers}
            keyLabel={t("opencode.headerName")}
            valueLabel={t("opencode.headerValue")}
            keyPlaceholder={t("opencode.headerNamePlaceholder")}
            valuePlaceholder={t("opencode.headerValuePlaceholder")}
            removeLabel={t("opencode.removeHeader")}
            placeholderPrefixes={[OPENCODE_HEADER_DRAFT_PREFIX]}
            onKeyChange={(oldKey, newKey) => {
              const next = renameHeader(headers, oldKey, newKey);
              if (!next) return false;
              onHeadersChange(next);
              return true;
            }}
            onValueChange={(key, value) =>
              onHeadersChange({ ...headers, [key]: value })
            }
            onRemove={(key) => onHeadersChange(withoutKey(headers, key))}
          />
        )}
      </div>
    </div>
  );
}

/** Extra provider options; the section opens once any option exists. */
export function OpenCodeExtraOptionsSection({
  extraOptions,
  onExtraOptionsChange,
}: {
  extraOptions: StringRecord;
  onExtraOptionsChange: (options: StringRecord) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(() => Object.keys(extraOptions).length > 0);

  useEffect(() => {
    if (Object.keys(extraOptions).length > 0) {
      setOpen(true);
    }
  }, [extraOptions]);

  return (
    <Collapsible
      open={open}
      onOpenChange={setOpen}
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
                open && "rotate-90",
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
            setOpen(true);
            onExtraOptionsChange({
              ...extraOptions,
              [`${OPENCODE_EXTRA_OPTION_DRAFT_PREFIX}${Date.now()}`]: "",
            });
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
          <KeyValueRows
            entries={extraOptions}
            keyLabel={t("opencode.extraOptionKey")}
            valueLabel={t("opencode.extraOptionValue")}
            keyPlaceholder={t("opencode.extraOptionKeyPlaceholder")}
            valuePlaceholder={t("opencode.extraOptionValuePlaceholder")}
            removeLabel={t("common.delete")}
            onKeyChange={(oldKey, newKey) => {
              if (oldKey === newKey) return;
              onExtraOptionsChange(
                renameKey(extraOptions, oldKey, newKey.trim() || oldKey),
              );
            }}
            onValueChange={(key, value) =>
              onExtraOptionsChange({ ...extraOptions, [key]: value })
            }
            onRemove={(key) =>
              onExtraOptionsChange(withoutKey(extraOptions, key))
            }
          />
        )}
      </CollapsibleContent>
    </Collapsible>
  );
}
