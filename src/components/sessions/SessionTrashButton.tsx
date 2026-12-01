/**
 * Session trash (CCS-722): deleted sessions stay restorable for 30 days.
 * A toolbar button opens the trash list with restore / delete-forever.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ArchiveRestore, RotateCcw, Trash, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import {
  sessionTrashApi,
  type SessionTrashEntry,
} from "@/lib/api/sessionTrash";
import { queryKeys } from "@/lib/query/keys";
import { extractErrorMessage } from "@/utils/errorUtils";
import { appLocale } from "@/lib/intlFormat";

const DAY_MS = 24 * 60 * 60 * 1000;

export function SessionTrashButton() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            aria-label={t("sessionManager.trash.title")}
            variant="ghost"
            size="icon"
            className="size-7"
            onClick={() => setOpen(true)}
          >
            <ArchiveRestore className="size-3.5" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>{t("sessionManager.trash.title")}</TooltipContent>
      </Tooltip>
      {open && <SessionTrashDialog open={open} onOpenChange={setOpen} />}
    </>
  );
}

export function SessionTrashDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: entries = [], isLoading } = useQuery({
    queryKey: queryKeys.sessionTrash,
    queryFn: () => sessionTrashApi.list(),
    enabled: open,
  });

  const refresh = async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.sessionTrash });
    await queryClient.invalidateQueries({ queryKey: queryKeys.sessions });
  };

  const restore = useAppMutation({
    mutationFn: (id: string) => sessionTrashApi.restore(id),
    onSuccess: async () => {
      await refresh();
      toast.success(t("sessionManager.trash.restored"));
    },
    onError: (error) =>
      toast.error(t("sessionManager.trash.restoreFailed"), {
        description: extractErrorMessage(error),
      }),
  });

  const purge = useAppMutation({
    mutationFn: (id?: string) => sessionTrashApi.purge(id),
    onSuccess: refresh,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  const daysLeft = (entry: SessionTrashEntry) =>
    Math.max(0, Math.ceil((entry.expiresAt - Date.now()) / DAY_MS));

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-[560px]">
        <DialogHeader>
          <DialogTitle>{t("sessionManager.trash.title")}</DialogTitle>
          <DialogDescription>
            {t("sessionManager.trash.description")}
          </DialogDescription>
        </DialogHeader>
        <div className="max-h-[50vh] space-y-2 overflow-y-auto px-6 py-2">
          {!isLoading && entries.length === 0 && (
            <p className="py-6 text-center text-sm text-muted-foreground">
              {t("sessionManager.trash.empty")}
            </p>
          )}
          {entries.map((entry) => (
            <div
              key={entry.id}
              data-testid="session-trash-entry"
              className="flex items-center gap-3 rounded-md border px-3 py-2"
            >
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium">
                  {entry.title || entry.sessionId}
                </p>
                <p className="truncate text-xs text-muted-foreground">
                  {entry.providerId} ·{" "}
                  {new Date(entry.deletedAt).toLocaleString(appLocale())} ·{" "}
                  {t("sessionManager.trash.daysLeft", {
                    days: daysLeft(entry),
                  })}
                </p>
                {!entry.restorable && (
                  <p className="text-xs text-amber-600 dark:text-amber-400">
                    {t("sessionManager.trash.notRestorable")}
                  </p>
                )}
              </div>
              <Button
                size="sm"
                variant="outline"
                className="h-7 gap-1 px-2 text-xs"
                disabled={!entry.restorable || restore.isPending}
                onClick={() => restore.mutate(entry.id)}
              >
                <RotateCcw className="size-3" />
                {t("sessionManager.trash.restore")}
              </Button>
              <Button
                size="icon"
                variant="ghost"
                className="size-7"
                aria-label={t("sessionManager.trash.deleteForever")}
                disabled={purge.isPending}
                onClick={() => purge.mutate(entry.id)}
              >
                <Trash className="size-3.5" />
              </Button>
            </div>
          ))}
        </div>
        <DialogFooter>
          <Button
            variant="destructive"
            size="sm"
            className="gap-1.5"
            disabled={entries.length === 0 || purge.isPending}
            onClick={() => purge.mutate(undefined)}
          >
            <Trash2 className="size-3.5" />
            {t("sessionManager.trash.emptyTrash")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
