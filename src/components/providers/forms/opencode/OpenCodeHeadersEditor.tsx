import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { Plus, Trash2 } from "lucide-react";
import { OPENCODE_HEADER_DRAFT_PREFIX } from "../helpers/opencodeFormUtils";
import { ExtraOptionKeyInput } from "./OpenCodeKeyInputs";

interface OpenCodeHeadersEditorProps {
  headers: Record<string, string>;
  onHeadersChange: (headers: Record<string, string>) => void;
}

/** Optional HTTP headers sent with OpenCode provider requests. */
export function OpenCodeHeadersEditor({
  headers,
  onHeadersChange,
}: OpenCodeHeadersEditorProps) {
  const { t } = useTranslation();

  // Header handlers
  const handleAddHeader = () => {
    const newKey = `${OPENCODE_HEADER_DRAFT_PREFIX}${Date.now()}`;
    onHeadersChange({
      ...headers,
      [newKey]: "",
    });
  };

  const handleRemoveHeader = (key: string) => {
    const newHeaders = { ...headers };
    delete newHeaders[key];
    onHeadersChange(newHeaders);
  };

  const handleHeaderKeyChange = (oldKey: string, newKey: string): boolean => {
    const trimmedKey = newKey.trim();
    if (!trimmedKey || oldKey === trimmedKey) return false;

    const normalizedKey = trimmedKey.toLowerCase();
    const hasDuplicate = Object.keys(headers).some(
      (key) => key !== oldKey && key.toLowerCase() === normalizedKey,
    );
    if (hasDuplicate) return false;

    const newHeaders: Record<string, string> = {};
    for (const [key, value] of Object.entries(headers)) {
      if (key === oldKey) newHeaders[trimmedKey] = value;
      else newHeaders[key] = value;
    }
    onHeadersChange(newHeaders);
    return true;
  };

  const handleHeaderValueChange = (key: string, value: string) => {
    onHeadersChange({
      ...headers,
      [key]: value,
    });
  };

  return (
    <div className="space-y-2 border-l border-border-default pl-3">
      <div className="flex items-start justify-between gap-3">
        <div className="max-w-3xl space-y-1">
          <FormLabel>
            {t("opencode.headers", { defaultValue: "Headers" })}
          </FormLabel>
          <p className="text-xs text-muted-foreground">
            {t("opencode.headersHint", {
              defaultValue:
                "Optional HTTP headers sent with provider requests, such as HTTP-Referer or X-Title.",
            })}
          </p>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={handleAddHeader}
          aria-label={t("opencode.addHeader", { defaultValue: "Add header" })}
          className="h-7 gap-1"
        >
          <Plus className="h-3.5 w-3.5" />
          {t("opencode.addHeader", { defaultValue: "Add" })}
        </Button>
      </div>

      <div className="max-w-3xl">
        {Object.keys(headers).length === 0 ? (
          <p className="text-sm text-muted-foreground py-1">
            {t("opencode.noHeaders", {
              defaultValue: "No custom headers configured",
            })}
          </p>
        ) : (
          <div className="space-y-2">
            <div className="flex items-center gap-2 text-xs text-muted-foreground px-1 mb-1">
              <span className="flex-1">
                {t("opencode.headerName", { defaultValue: "Header" })}
              </span>
              <span className="flex-1">
                {t("opencode.headerValue", { defaultValue: "Value" })}
              </span>
              <span className="w-9" />
            </div>
            {Object.entries(headers).map(([key, value]) => (
              <div key={key} className="flex items-center gap-2">
                <ExtraOptionKeyInput
                  optionKey={key}
                  onChange={(newKey) => handleHeaderKeyChange(key, newKey)}
                  placeholder={t("opencode.headerNamePlaceholder", {
                    defaultValue: "X-Title",
                  })}
                  placeholderPrefixes={[OPENCODE_HEADER_DRAFT_PREFIX]}
                />
                <Input
                  value={value}
                  onChange={(e) => handleHeaderValueChange(key, e.target.value)}
                  placeholder={t("opencode.headerValuePlaceholder", {
                    defaultValue: "CC Switch",
                  })}
                  className="flex-1"
                />
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={() => handleRemoveHeader(key)}
                  aria-label={t("opencode.removeHeader", {
                    defaultValue: "Remove header",
                  })}
                  className="h-9 w-9 text-muted-foreground hover:text-destructive"
                >
                  <Trash2 className="h-4 w-4" />
                </Button>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
