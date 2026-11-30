import type { HTMLAttributes } from "react";
import { cn } from "@/lib/utils";

/**
 * Loading placeholder. Uses the `muted` theme token so it is visible in both
 * light and dark mode (instead of hard-coded `bg-gray-100`).
 */
export function Skeleton({
  className,
  ...props
}: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      aria-hidden="true"
      data-slot="skeleton"
      className={cn("animate-pulse rounded-md bg-muted", className)}
      {...props}
    />
  );
}

/** Placeholder shown while a lazily loaded page is fetched (CCS-529). */
export function ViewSkeleton() {
  return (
    <div
      className="flex flex-1 flex-col gap-3 px-6 pt-4"
      role="status"
      aria-busy="true"
      data-testid="view-skeleton"
    >
      <Skeleton className="h-8 w-1/3" />
      <Skeleton className="h-24 w-full" />
      <Skeleton className="h-24 w-full" />
    </div>
  );
}
