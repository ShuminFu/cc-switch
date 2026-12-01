import { useTranslation } from "react-i18next";
import type { LiveFileDiff } from "@/lib/api/liveConfig";
import { cn } from "@/lib/utils";

/** Last path segment, for compact headers */
export function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function lineClass(line: string): string {
  if (line.startsWith("@@")) return "text-sky-600 dark:text-sky-400";
  if (line.startsWith("+"))
    return "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300";
  if (line.startsWith("-"))
    return "bg-red-500/10 text-red-700 dark:text-red-300";
  return "text-muted-foreground";
}

/** Renders one redacted unified diff produced by the backend */
export function DiffView({ diff }: { diff: LiveFileDiff }) {
  const { t } = useTranslation();
  const lines = diff.diff ? diff.diff.replace(/\n$/, "").split("\n") : [];
  return (
    <div className="rounded-lg border border-border overflow-hidden">
      <div className="flex items-center justify-between gap-2 bg-muted/50 px-3 py-1.5 text-xs">
        <span className="font-mono truncate" title={diff.path}>
          {diff.path}
        </span>
        <span className="shrink-0 text-muted-foreground">
          {t(`liveConfig.status.${diff.status}`, { defaultValue: diff.status })}
          {diff.status !== "unchanged" && (
            <>
              {" · "}
              <span className="text-emerald-600">+{diff.added}</span>{" "}
              <span className="text-red-600">-{diff.removed}</span>
            </>
          )}
        </span>
      </div>
      {lines.length > 0 ? (
        <pre className="max-h-72 overflow-auto text-xs leading-5 font-mono">
          {lines.map((line, i) => (
            <div key={i} className={cn("px-3 whitespace-pre", lineClass(line))}>
              {line || " "}
            </div>
          ))}
        </pre>
      ) : (
        <p className="px-3 py-2 text-xs text-muted-foreground">
          {t("liveConfig.noChanges")}
        </p>
      )}
      {diff.truncated && (
        <p className="px-3 py-1 text-xs text-amber-600">
          {t("liveConfig.diffTruncated")}
        </p>
      )}
    </div>
  );
}
