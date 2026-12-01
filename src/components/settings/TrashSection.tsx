import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { RotateCcw, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { Button } from "@/components/ui/button";
import { trashApi, type TrashItem } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";

export const trashQueryKey = ["trash"] as const;

/** FEAT-16 / UX-15: lists deleted items and restores them. */
export function TrashSection() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const { data: items = [], isLoading } = useQuery({
    queryKey: trashQueryKey,
    queryFn: trashApi.list,
  });

  const refresh = async (item?: TrashItem) => {
    await queryClient.invalidateQueries({ queryKey: trashQueryKey });
    if (item?.kind === "provider" && item.app) {
      await queryClient.invalidateQueries({
        queryKey: ["providers", item.app],
      });
    }
    if (item?.kind === "mcp") {
      await queryClient.invalidateQueries({ queryKey: ["mcp"] });
    }
    if (item?.kind === "prompt") {
      await queryClient.invalidateQueries({ queryKey: ["prompts"] });
    }
    if (item?.kind === "skill") {
      await queryClient.invalidateQueries({ queryKey: ["skills"] });
    }
    if (item?.kind === "profile") {
      await queryClient.invalidateQueries({ queryKey: ["profiles"] });
    }
    if (item?.kind === "session") {
      await queryClient.invalidateQueries({ queryKey: ["sessions"] });
    }
    if (item?.kind === "universalProvider") {
      await queryClient.invalidateQueries({ queryKey: ["universalProviders"] });
    }
  };

  const kindLabel = (item: TrashItem) => {
    switch (item.kind) {
      case "provider":
        return t("trash.kindProvider", { app: item.app ?? "" });
      case "mcp":
        return t("trash.kindMcp");
      case "prompt":
        return t("trash.kindPrompt", { app: item.app ?? "" });
      case "skill":
        return t("trash.kindSkill");
      case "profile":
        return t("trash.kindProfile");
      case "universalProvider":
        return t("trash.kindUniversalProvider");
      case "session":
        return t("trash.kindSession");
    }
  };

  const onError = (error: unknown) =>
    toast.error(t("common.operationFailed"), {
      description: extractErrorMessage(error) || undefined,
    });

  const restore = useMutation({
    mutationFn: (item: TrashItem) => trashApi.restore(item.id),
    onSuccess: async (_d, item) => {
      await refresh(item);
      toast.success(t("trash.restored", { name: item.name }));
    },
    onError,
  });
  const remove = useMutation({
    mutationFn: (item: TrashItem) => trashApi.remove(item.id),
    onSuccess: () => refresh(),
    onError,
  });
  const empty = useMutation({
    mutationFn: trashApi.empty,
    onSuccess: () => refresh(),
    onError,
  });

  const formatDate = (secs: number) =>
    new Date(secs * 1000).toLocaleString(i18n.language);

  if (isLoading) {
    return (
      <p className="text-sm text-muted-foreground">{t("common.loading")}</p>
    );
  }

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground">
          {t("trash.retentionHint")}
        </p>
        <Button
          variant="outline"
          size="sm"
          disabled={items.length === 0 || empty.isPending}
          onClick={() => empty.mutate()}
        >
          {t("trash.empty")}
        </Button>
      </div>
      {items.length === 0 ? (
        <p className="text-sm text-muted-foreground" data-testid="trash-empty">
          {t("trash.noItems")}
        </p>
      ) : (
        <ul className="divide-y divide-border/60 rounded-lg border">
          {items.map((item) => (
            <li
              key={item.id}
              className="flex items-center justify-between gap-3 px-3 py-2"
            >
              <div className="min-w-0">
                <div className="truncate text-sm font-medium">{item.name}</div>
                <div className="text-xs text-muted-foreground">
                  {kindLabel(item)}
                  {" · "}
                  {t("trash.deletedAt", { date: formatDate(item.deletedAt) })}
                </div>
              </div>
              <div className="flex shrink-0 gap-1">
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={t("trash.restore")}
                  title={t("trash.restore")}
                  disabled={restore.isPending}
                  onClick={() => restore.mutate(item)}
                >
                  <RotateCcw className="size-4" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={t("trash.deleteForever")}
                  title={t("trash.deleteForever")}
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(item)}
                >
                  <Trash2 className="size-4" />
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
