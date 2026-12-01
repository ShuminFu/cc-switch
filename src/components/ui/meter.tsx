import { cn } from "@/lib/utils";

/**
 * A horizontal usage bar with progressbar semantics (CCS-1323): the fill
 * colour is never the only signal, assistive technology gets the label and
 * the percentage. Values above 100 % render as a full bar but report the
 * real percentage through `aria-valuetext`.
 */
export function Meter({
  value,
  label,
  labelledBy,
  valueText,
  className,
  indicatorClassName,
}: {
  /** Percentage, 0–100 (larger values are clamped for the bar). */
  value: number;
  /** Accessible name, e.g. "Budget for Relay: Today". */
  label?: string;
  /** Or the ids of visible elements that name it. */
  labelledBy?: string;
  /** Spoken value; defaults to the rounded percentage. */
  valueText?: string;
  className?: string;
  indicatorClassName?: string;
}) {
  const clamped = Math.min(
    100,
    Math.max(0, Number.isFinite(value) ? value : 0),
  );
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-labelledby={labelledBy}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(clamped)}
      aria-valuetext={valueText ?? `${Math.round(value)}%`}
      className={cn("h-1 w-full overflow-hidden rounded bg-muted", className)}
    >
      <div
        className={cn("h-full", indicatorClassName)}
        style={{ width: `${clamped}%` }}
      />
    </div>
  );
}
