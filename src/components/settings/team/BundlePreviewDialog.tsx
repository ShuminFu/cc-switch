import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import type { BundlePreview } from "@/lib/api/teamSync";
import { PolicySummary } from "./PolicySummary";

export interface BundleApplyRequest {
  selected: string[];
  secrets: Record<string, Record<string, string>>;
  overrides: string[];
}

interface BundlePreviewDialogProps {
  preview: BundlePreview | null;
  overrides: string[];
  busy?: boolean;
  /** CL-04: the join dialog subscribes and applies in one step. */
  confirmLabel?: string;
  onApply: (request: BundleApplyRequest) => void;
  onCancel: () => void;
}

const CHANGE_CLASS: Record<string, string> = {
  added: "text-emerald-600 dark:text-emerald-400",
  changed: "text-blue-600 dark:text-blue-400",
  removed: "text-destructive",
  unchanged: "text-muted-foreground",
  exists: "text-amber-600 dark:text-amber-400",
};

/**
 * TS-03: what a team bundle update would change, item by item. Locally
 * edited items and pinned overrides are not selected by default; new
 * providers ask for the member's own keys.
 */
export function BundlePreviewDialog({
  preview,
  overrides: initialOverrides,
  busy,
  confirmLabel,
  onApply,
  onCancel,
}: BundlePreviewDialogProps) {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [overrides, setOverrides] = useState<Set<string>>(new Set());
  const [secrets, setSecrets] = useState<
    Record<string, Record<string, string>>
  >({});

  useEffect(() => {
    if (!preview) return;
    setSelected(
      new Set(
        preview.items.filter((i) => i.selectedByDefault).map((i) => i.key),
      ),
    );
    setOverrides(new Set(initialOverrides));
    setSecrets({});
  }, [preview, initialOverrides]);

  const actionable = useMemo(
    () => (preview?.items ?? []).filter((i) => i.change !== "unchanged"),
    [preview],
  );
  const unchanged = (preview?.items.length ?? 0) - actionable.length;

  const toggle = (set: Set<string>, key: string, on: boolean) => {
    const next = new Set(set);
    if (on) next.add(key);
    else next.delete(key);
    return next;
  };

  return (
    <Dialog open={!!preview} onOpenChange={(o) => !o && onCancel()}>
      <DialogContent className="max-w-3xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle>
            {t("teamSync.team.previewTitle", {
              team: preview?.team ?? "",
              version: preview?.bundleVersion ?? 0,
            })}
          </DialogTitle>
          <DialogDescription>
            {preview?.previousVersion != null
              ? t("teamSync.team.previewFrom", {
                  version: preview.previousVersion,
                })
              : t("teamSync.team.previewFirst")}
          </DialogDescription>
        </DialogHeader>
        <ul className="max-h-[55vh] space-y-2 overflow-y-auto px-6">
          {actionable.length === 0 && (
            <li className="text-sm text-muted-foreground">
              {t("teamSync.team.upToDate")}
            </li>
          )}
          {actionable.map((item) => {
            const id = `bundle-item-${item.key}`;
            const isSelected = selected.has(item.key);
            const pinned = overrides.has(item.key);
            return (
              <li
                key={item.key}
                className="space-y-2 rounded-lg border border-border/60 p-3"
                data-testid="bundle-item"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <Checkbox
                    id={id}
                    checked={isSelected && !pinned}
                    disabled={pinned}
                    onCheckedChange={(v) =>
                      setSelected((s) => toggle(s, item.key, v === true))
                    }
                  />
                  <label htmlFor={id} className="text-sm font-medium">
                    {item.name}
                  </label>
                  <span className="text-xs text-muted-foreground">
                    {t(`teamSync.kinds.${item.kind}`)}
                  </span>
                  <span className={`text-xs ${CHANGE_CLASS[item.change]}`}>
                    {t(`teamSync.team.change.${item.change}`)}
                  </span>
                  {item.localModified && (
                    <span className="text-xs text-amber-600 dark:text-amber-400">
                      {t("teamSync.team.localModified")}
                    </span>
                  )}
                  <label className="ml-auto flex items-center gap-1 text-xs">
                    <Checkbox
                      checked={pinned}
                      aria-label={t("teamSync.team.keepLocal")}
                      onCheckedChange={(v) =>
                        setOverrides((s) => toggle(s, item.key, v === true))
                      }
                    />
                    {t("teamSync.team.keepLocal")}
                  </label>
                </div>
                {item.fields.length > 0 && (
                  <table className="w-full table-fixed text-xs">
                    <tbody>
                      {item.fields.map((f) => (
                        <tr key={f.field} className="align-top">
                          <td className="w-1/5 font-mono">{f.field}</td>
                          <td className="break-all font-mono text-muted-foreground line-through">
                            {f.local ?? ""}
                          </td>
                          <td className="break-all font-mono">
                            {f.remote ?? ""}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
                {isSelected &&
                  !pinned &&
                  item.requiredSecrets.map((path) => (
                    <Input
                      key={path}
                      type="password"
                      autoComplete="off"
                      className="h-8 text-xs"
                      aria-label={t("teamSync.team.secretFor", {
                        field: path,
                      })}
                      placeholder={t("teamSync.team.secretFor", {
                        field: path,
                      })}
                      value={secrets[item.key]?.[path] ?? ""}
                      onChange={(e) =>
                        setSecrets((prev) => ({
                          ...prev,
                          [item.key]: {
                            ...prev[item.key],
                            [path]: e.target.value,
                          },
                        }))
                      }
                    />
                  ))}
              </li>
            );
          })}
        </ul>
        {preview?.policy && (
          <div className="px-6">
            <PolicySummary policy={preview.policy} />
          </div>
        )}
        {unchanged > 0 && (
          <p className="px-6 text-xs text-muted-foreground">
            {t("teamSync.team.unchangedCount", { count: unchanged })}
          </p>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button
            disabled={busy}
            onClick={() =>
              onApply({
                selected: [...selected].filter((k) => !overrides.has(k)),
                secrets,
                overrides: [...overrides],
              })
            }
          >
            {confirmLabel ?? t("teamSync.team.apply")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
