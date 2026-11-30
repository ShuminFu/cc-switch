/** Read-only rendering of a unified diff (CCS-715 / CCS-716). */
import { cn } from "@/lib/utils";

function lineClass(line: string): string {
  if (line.startsWith("+++") || line.startsWith("---")) {
    return "text-muted-foreground";
  }
  if (line.startsWith("@@")) return "text-sky-600 dark:text-sky-400";
  if (line.startsWith("+")) {
    return "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300";
  }
  if (line.startsWith("-")) {
    return "bg-red-500/10 text-red-700 dark:text-red-300";
  }
  return "";
}

export function UnifiedDiffView({
  diff,
  className,
}: {
  diff: string;
  className?: string;
}) {
  const lines = diff.replace(/\n$/, "").split("\n");
  return (
    <pre
      className={cn(
        "max-h-72 overflow-auto rounded-md border border-border bg-muted/30 p-2 font-mono text-xs leading-5",
        className,
      )}
    >
      {lines.map((line, index) => (
        <div key={index} className={cn("whitespace-pre", lineClass(line))}>
          {line || " "}
        </div>
      ))}
    </pre>
  );
}
