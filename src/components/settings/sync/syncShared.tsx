import type { ReactNode } from "react";
import { Loader2 } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import type { SyncEndpointChange } from "@/lib/api/settings";
import { formatDateTime } from "@/lib/locale";

// ─── Types ──────────────────────────────────────────────────

export type ActionState =
  | "idle"
  | "testing"
  | "saving"
  | "uploading"
  | "downloading"
  | "fetching_remote";

export type SyncType = "webdav" | "s3";

export type DialogType =
  | "upload"
  | "download"
  | "endpoint_review"
  | "conflict"
  | "mutual_exclusion"
  | null;

/** i18n namespace of a sync backend; every UI string lives under it. */
export type SyncI18nPrefix = "settings.webdavSync" | "settings.s3Sync";

export type TranslateFn = (
  key: string,
  options?: Record<string, unknown>,
) => string;

// ─── Helpers ────────────────────────────────────────────────

/**
 * SEC-02: a downloaded snapshot changed where existing providers send their
 * API keys. That is expected after editing on another device, but it is also
 * what a compromised sync remote would do, so always surface it.
 */
export function warnEndpointChanges(
  changes: SyncEndpointChange[] | undefined,
  t: TranslateFn,
) {
  if (!changes || changes.length === 0) return;
  toast.warning(
    t("settings.syncEndpointChanges.title", { count: changes.length }),
    {
      description: changes
        .map(
          (c) =>
            `${c.providerName} (${c.appType}): ${c.before.join(", ")} → ${c.after.join(", ") || "—"}`,
        )
        .join("\n"),
      duration: 15000,
      closeButton: true,
    },
  );
}

/** Format an RFC 3339 date string for display; falls back to raw string. */
export function formatDate(rfc3339: string): string {
  const d = new Date(rfc3339);
  return Number.isNaN(d.getTime()) ? rfc3339 : formatDateTime(d);
}

export function formatDbCompatVersion(version?: number | null): string | null {
  return typeof version === "number" ? `db-v${version}` : null;
}

export function errorMessage(error: unknown): string {
  return (error as Error)?.message ?? String(error);
}

// ─── ActionButton ───────────────────────────────────────────

/** Reusable button with loading spinner. */
export function ActionButton({
  actionState,
  targetState,
  alsoActiveFor,
  icon: Icon,
  activeLabel,
  idleLabel,
  disabled,
  ...props
}: {
  actionState: ActionState;
  targetState: ActionState;
  alsoActiveFor?: ActionState[];
  icon: LucideIcon;
  activeLabel: ReactNode;
  idleLabel: ReactNode;
} & Omit<React.ComponentPropsWithoutRef<typeof Button>, "children">) {
  const isActive =
    actionState === targetState ||
    (alsoActiveFor?.includes(actionState) ?? false);
  return (
    <Button {...props} disabled={actionState !== "idle" || disabled}>
      <span className="inline-flex items-center gap-2">
        {isActive ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
        ) : (
          <Icon className="h-3.5 w-3.5" />
        )}
        {isActive ? activeLabel : idleLabel}
      </span>
    </Button>
  );
}
