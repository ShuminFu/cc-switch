import { useState } from "react";
import { ArrowDown, ArrowUp, KeyRound, Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { ApiKeyPoolEntry } from "@/types";

interface ApiKeyPoolEditorProps {
  entries: ApiKeyPoolEntry[];
  onChange: (entries: ApiKeyPoolEntry[]) => void;
}

const move = (entries: ApiKeyPoolEntry[], from: number, delta: number) => {
  const to = from + delta;
  if (to < 0 || to >= entries.length) return entries;
  const next = [...entries];
  const [entry] = next.splice(from, 1);
  next.splice(to, 0, entry);
  return next;
};

/**
 * Extra API keys for one provider (PRODUCT-32, CCS-097). The proxy uses the
 * provider's own key first, then these in order, moving on after a 429 or
 * 401 before it fails over to another provider. Keys never appear in logs or
 * the request trace, only their labels.
 */
export function ApiKeyPoolEditor({ entries, onChange }: ApiKeyPoolEditorProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(entries.length > 0);

  const update = (index: number, patch: Partial<ApiKeyPoolEntry>) =>
    onChange(
      entries.map((entry, i) => (i === index ? { ...entry, ...patch } : entry)),
    );

  return (
    <div className="rounded-lg border border-border/50 bg-muted/20">
      <button
        type="button"
        className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <span className="flex items-center gap-2 text-sm font-medium">
          <KeyRound className="h-4 w-4" />
          {t("providerAdvanced.keyPool.title", {
            defaultValue: "API key pool",
          })}
        </span>
        <span className="text-xs text-muted-foreground">
          {t("providerAdvanced.keyPool.count", {
            defaultValue: "Extra keys: {{n}}",
            n: entries.length,
          })}
        </span>
      </button>
      {open && (
        <div className="space-y-3 border-t border-border/50 px-4 py-3">
          <p className="text-xs text-muted-foreground">
            {t("providerAdvanced.keyPool.description", {
              defaultValue:
                "Used by the local proxy only. Requests start with the provider's own key and move to the next key after a 429 or 401 before failing over. Labels, never keys, appear in logs.",
            })}
          </p>
          {entries.length > 0 && (
            <ol className="space-y-2">
              {entries.map((entry, index) => {
                const position = index + 1;
                const labelId = `key-pool-label-${index}`;
                const keyId = `key-pool-key-${index}`;
                return (
                  <li
                    key={index}
                    className="flex flex-wrap items-end gap-2"
                    data-testid={`key-pool-entry-${index}`}
                  >
                    <div className="w-32 space-y-1">
                      <Label htmlFor={labelId} className="text-xs">
                        {t("providerAdvanced.keyPool.label", {
                          defaultValue: "Label {{position}}",
                          position,
                        })}
                      </Label>
                      <Input
                        id={labelId}
                        className="h-8 text-xs"
                        placeholder={`key${position}`}
                        value={entry.label ?? ""}
                        onChange={(event) =>
                          update(index, { label: event.target.value })
                        }
                      />
                    </div>
                    <div className="min-w-0 flex-1 space-y-1">
                      <Label htmlFor={keyId} className="text-xs">
                        {t("providerAdvanced.keyPool.key", {
                          defaultValue: "API key {{position}}",
                          position,
                        })}
                      </Label>
                      <Input
                        id={keyId}
                        type="password"
                        autoComplete="off"
                        className="h-8 font-mono text-xs"
                        value={entry.key}
                        onChange={(event) =>
                          update(index, { key: event.target.value })
                        }
                      />
                    </div>
                    <div className="flex items-center gap-1">
                      <Button
                        type="button"
                        size="icon"
                        variant="ghost"
                        className="h-8 w-8"
                        disabled={index === 0}
                        aria-label={t("providerAdvanced.keyPool.moveUp", {
                          defaultValue: "Move key {{position}} up",
                          position,
                        })}
                        onClick={() => onChange(move(entries, index, -1))}
                      >
                        <ArrowUp className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        type="button"
                        size="icon"
                        variant="ghost"
                        className="h-8 w-8"
                        disabled={index === entries.length - 1}
                        aria-label={t("providerAdvanced.keyPool.moveDown", {
                          defaultValue: "Move key {{position}} down",
                          position,
                        })}
                        onClick={() => onChange(move(entries, index, 1))}
                      >
                        <ArrowDown className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        type="button"
                        size="icon"
                        variant="ghost"
                        className="h-8 w-8"
                        aria-label={t("providerAdvanced.keyPool.remove", {
                          defaultValue: "Remove key {{position}}",
                          position,
                        })}
                        onClick={() =>
                          onChange(entries.filter((_, i) => i !== index))
                        }
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </li>
                );
              })}
            </ol>
          )}
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => onChange([...entries, { label: "", key: "" }])}
          >
            <Plus className="mr-1 h-4 w-4" />
            {t("providerAdvanced.keyPool.add", { defaultValue: "Add key" })}
          </Button>
        </div>
      )}
    </div>
  );
}
