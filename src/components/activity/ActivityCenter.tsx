import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Activity,
  ArrowLeftRight,
  Bell,
  CheckCheck,
  CircleAlert,
  CloudCheck,
  CloudDownload,
  CloudOff,
  DatabaseZap,
  Download,
  Gauge,
  KeyRound,
  PackageCheck,
  ShieldAlert,
  Smartphone,
  Undo2,
  Newspaper,
  TrendingUp,
  Code2,
  Users,
  Wallet,
  Webhook,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { activityApi, type ActivityEvent } from "@/lib/api";
import { listen } from "@tauri-apps/api/event";
import { cn } from "@/lib/utils";
import { ActivityNotificationSettings } from "./ActivityNotificationSettings";
import { DigestUptime } from "./DigestUptime";
import { requestUsageFocus } from "@/lib/usageFocus";

export const activityKeys = {
  list: ["activity", "list"] as const,
  unread: ["activity", "unread"] as const,
};

const KIND_ICONS: Record<string, LucideIcon> = {
  failover_switched: ArrowLeftRight,
  breaker_opened: CircleAlert,
  limit_reached: Gauge,
  sync_done: CloudCheck,
  sync_failed: CloudOff,
  migration_done: DatabaseZap,
  import_done: Download,
  budget_threshold: Wallet,
  webhook_failed: Webhook,
  usage_digest: Newspaper,
  usage_anomaly: TrendingUp,
  hook_failed: Code2,
  sync_remote_applied: CloudDownload,
  key_rotated: KeyRound,
  apply_rolled_back: Undo2,
  skill_updates_available: PackageCheck,
  secret_detected: ShieldAlert,
  team_bundle_update: Users,
  team_bundle_invalid: ShieldAlert,
  remote_action: Smartphone,
};

const KIND_TONES: Record<string, string> = {
  breaker_opened: "text-red-500",
  limit_reached: "text-amber-500",
  sync_failed: "text-red-500",
  failover_switched: "text-blue-500",
  budget_threshold: "text-amber-500",
  webhook_failed: "text-red-500",
  usage_anomaly: "text-red-500",
  hook_failed: "text-red-500",
  apply_rolled_back: "text-amber-500",
  secret_detected: "text-amber-500",
  team_bundle_update: "text-violet-500",
  team_bundle_invalid: "text-amber-500",
};

/** Localized one-line message for an event. */
export function ActivityMessage({ event }: { event: ActivityEvent }) {
  const { t } = useTranslation();
  const payload = (event.payload ?? {}) as Record<string, unknown>;
  const str = (v: unknown) => (v == null ? "" : String(v));
  const message = t(`activity.kinds.${event.kind}`, {
    // CO-01..CO-09 payload fields (budgetName, threshold, totalCostUsd, ...).
    ...Object.fromEntries(
      Object.entries(payload)
        .filter(([, v]) => v == null || typeof v !== "object")
        .map(([k, v]) => [k, str(v)]),
    ),
    app: event.app ?? "",
    provider: str(payload.providerName ?? payload.providerId),
    service: str(payload.service),
    error: str(payload.error),
    from: str(payload.from),
    to: str(payload.to),
    defaultValue: event.kind,
  });
  if (event.kind === "usage_digest") {
    return (
      <span data-testid={`activity-${event.kind}`}>
        {message}
        <DigestUptime payload={event.payload} />
      </span>
    );
  }
  return <span data-testid={`activity-${event.kind}`}>{message}</span>;
}

/** FEAT-15: bell icon with unread badge and a drawer of recent events. */
export function ActivityCenter() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();

  const { data: unread = 0 } = useQuery({
    queryKey: activityKeys.unread,
    queryFn: activityApi.unreadCount,
  });
  const { data: events = [], refetch } = useQuery({
    queryKey: activityKeys.list,
    queryFn: () => activityApi.list(100),
    enabled: false,
  });

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen("activity-recorded", () => {
      void queryClient.invalidateQueries({ queryKey: ["activity"] });
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => undefined);
    return () => unlisten?.();
  }, [queryClient]);

  const invalidate = () =>
    queryClient.invalidateQueries({ queryKey: ["activity"] });
  const markAll = useMutation({
    mutationFn: activityApi.markAllRead,
    onSuccess: invalidate,
    meta: { toastOnError: true },
  });
  const clear = useMutation({
    mutationFn: activityApi.clear,
    onSuccess: invalidate,
    meta: { toastOnError: true },
  });

  const formatTime = (ms: number) =>
    new Date(ms).toLocaleString(i18n.language, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });

  return (
    <Popover onOpenChange={(open) => open && void refetch()}>
      <PopoverTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("activity.title")}
          title={t("activity.title")}
          className="relative hover:bg-black/5 dark:hover:bg-white/5"
        >
          <Bell className="w-4 h-4" />
          {unread > 0 && (
            <span
              data-testid="activity-unread"
              className="absolute -top-0.5 -right-0.5 min-w-4 h-4 px-1 rounded-full bg-red-500 text-[10px] leading-4 text-white text-center"
            >
              {unread > 99 ? "99+" : unread}
            </span>
          )}
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-96 p-0">
        <div className="flex items-center justify-between border-b px-3 py-2">
          <span className="text-sm font-semibold">{t("activity.title")}</span>
          <div className="flex gap-1">
            <Button
              variant="ghost"
              size="sm"
              className="h-7 gap-1 text-xs"
              disabled={unread === 0 || markAll.isPending}
              onClick={() => markAll.mutate()}
            >
              <CheckCheck className="size-3.5" />
              {t("activity.markAllRead")}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              className="h-7 text-xs"
              disabled={events.length === 0 || clear.isPending}
              onClick={() => clear.mutate()}
            >
              {t("activity.clear")}
            </Button>
          </div>
        </div>
        <div className="max-h-96 overflow-y-auto">
          {events.length === 0 ? (
            <p className="px-3 py-6 text-center text-sm text-muted-foreground">
              {t("activity.empty")}
            </p>
          ) : (
            <ul className="divide-y divide-border/60">
              {events.map((event) => {
                const Icon = KIND_ICONS[event.kind] ?? Activity;
                return (
                  <li
                    key={event.id}
                    className={cn(
                      "flex gap-2 px-3 py-2 text-sm",
                      !event.read && "bg-primary/5",
                    )}
                  >
                    <Icon
                      className={cn(
                        "mt-0.5 size-4 shrink-0",
                        KIND_TONES[event.kind] ?? "text-muted-foreground",
                      )}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="break-words">
                        <ActivityMessage event={event} />
                      </div>
                      <div className="flex items-center gap-2 text-xs text-muted-foreground">
                        {formatTime(event.createdAt)}
                        {event.payload?.link === "usage" && (
                          <button
                            type="button"
                            className="text-primary hover:underline"
                            onClick={() =>
                              requestUsageFocus(
                                typeof event.payload?.appType === "string"
                                  ? event.payload.appType
                                  : undefined,
                              )
                            }
                          >
                            {t("activity.openInspector")}
                          </button>
                        )}
                      </div>
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
        <ActivityNotificationSettings />
      </PopoverContent>
    </Popover>
  );
}
