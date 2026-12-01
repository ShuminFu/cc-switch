import { cn } from "@/lib/utils";

export interface UptimeBarDay {
  /** Local date, `YYYY-MM-DD`. */
  date: string;
  /** Successful share in percent; `null` = no requests that day. */
  pct: number | null;
  /** Tooltip text of the segment. */
  title: string;
}

/** Colour of a day by its uptime (OB-07). */
export function uptimeTone(pct: number | null): string {
  if (pct === null) return "bg-muted";
  if (pct >= 99) return "bg-emerald-500";
  if (pct >= 95) return "bg-lime-500";
  if (pct >= 80) return "bg-amber-500";
  return "bg-red-500";
}

/** `YYYY-MM-DD` of `d` in local time. */
export function localDate(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The `count` local dates ending with `last` (oldest first). */
export function lastDates(count: number, last: Date = new Date()): string[] {
  return Array.from({ length: count }, (_, i) => {
    const d = new Date(last);
    d.setDate(d.getDate() - (count - 1 - i));
    return localDate(d);
  });
}

/** One thin segment per day, coloured by uptime (OB-07). */
export function UptimeBar({
  days,
  label,
  className,
}: {
  days: UptimeBarDay[];
  label: string;
  className?: string;
}) {
  return (
    <div
      role="img"
      aria-label={label}
      title={label}
      className={cn("flex h-3 items-end gap-px", className)}
    >
      {days.map((d) => (
        <span
          key={d.date}
          title={d.title}
          data-pct={d.pct ?? ""}
          className={cn("h-full w-1 rounded-sm", uptimeTone(d.pct))}
        />
      ))}
    </div>
  );
}
