import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { ConflictSide, SyncConflict } from "@/lib/api/teamSync";

interface SyncConflictDialogProps {
  conflicts: SyncConflict[];
  open: boolean;
  busy?: boolean;
  onResolve: (resolutions: Record<string, ConflictSide>) => void;
  onCancel: () => void;
}

const formatTime = (ms: number | null) =>
  ms ? new Date(ms).toLocaleString() : "—";

/**
 * TS-01: records edited on this device and on another one since the last
 * sync. The user picks a side per record; nothing is uploaded until then.
 */
export function SyncConflictDialog({
  conflicts,
  open,
  busy,
  onResolve,
  onCancel,
}: SyncConflictDialogProps) {
  const { t } = useTranslation();
  const [choice, setChoice] = useState<Record<string, ConflictSide>>({});

  useEffect(() => {
    if (open) setChoice({});
  }, [open, conflicts]);

  const setAll = (side: ConflictSide) =>
    setChoice(Object.fromEntries(conflicts.map((c) => [c.key, side])));
  const complete = conflicts.every((c) => choice[c.key]);

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onCancel()}>
      <DialogContent className="max-w-3xl" zIndex="alert">
        <DialogHeader>
          <DialogTitle>{t("teamSync.conflicts.title")}</DialogTitle>
          <DialogDescription>
            {t("teamSync.conflicts.description", { count: conflicts.length })}
          </DialogDescription>
        </DialogHeader>
        <div className="flex gap-2 px-6">
          <Button size="sm" variant="outline" onClick={() => setAll("local")}>
            {t("teamSync.conflicts.allLocal")}
          </Button>
          <Button size="sm" variant="outline" onClick={() => setAll("remote")}>
            {t("teamSync.conflicts.allRemote")}
          </Button>
        </div>
        <ul className="max-h-[50vh] space-y-3 overflow-y-auto px-6">
          {conflicts.map((c) => (
            <li
              key={c.key}
              className="space-y-2 rounded-lg border border-border/60 p-3"
              data-testid="sync-conflict"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <p className="text-sm font-medium">{c.label}</p>
                  <p className="text-xs text-muted-foreground">
                    {t(`teamSync.kinds.${c.kind}`)}
                    {" · "}
                    {t("teamSync.conflicts.remoteFrom", {
                      device: c.remoteDevice ?? "—",
                      time: formatTime(c.remoteUpdatedAt),
                    })}
                  </p>
                </div>
                <div
                  className="flex gap-1"
                  role="radiogroup"
                  aria-label={c.label}
                >
                  {(["local", "remote"] as const).map((side) => (
                    <Button
                      key={side}
                      size="sm"
                      role="radio"
                      aria-checked={choice[c.key] === side}
                      variant={choice[c.key] === side ? "default" : "outline"}
                      onClick={() =>
                        setChoice((prev) => ({ ...prev, [c.key]: side }))
                      }
                    >
                      {side === "local"
                        ? c.localDeleted
                          ? t("teamSync.conflicts.keepDeleted")
                          : t("teamSync.conflicts.keepLocal")
                        : c.remoteDeleted
                          ? t("teamSync.conflicts.useDeleted")
                          : t("teamSync.conflicts.useRemote")}
                    </Button>
                  ))}
                </div>
              </div>
              {c.fields.length > 0 && (
                <table className="w-full table-fixed text-xs">
                  <thead>
                    <tr className="text-left text-muted-foreground">
                      <th className="w-1/5 font-normal">
                        {t("teamSync.conflicts.field")}
                      </th>
                      <th className="font-normal">
                        {t("teamSync.conflicts.thisDevice")}
                      </th>
                      <th className="font-normal">
                        {t("teamSync.conflicts.otherDevice")}
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {c.fields.map((f) => (
                      <tr key={f.field} className="align-top">
                        <td className="font-mono">{f.field}</td>
                        <td className="break-all font-mono">
                          {f.local ?? "—"}
                        </td>
                        <td className="break-all font-mono">
                          {f.remote ?? "—"}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </li>
          ))}
        </ul>
        <DialogFooter>
          <Button variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button
            disabled={!complete || busy}
            onClick={() => onResolve(choice)}
          >
            {t("teamSync.conflicts.apply")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
