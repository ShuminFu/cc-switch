import { Loader2 } from "lucide-react";
import { cn } from "@/lib/utils";

interface ViewFallbackProps {
  className?: string;
}

/** Suspense placeholder shown while a lazily loaded view chunk is fetched. */
export function ViewFallback({ className }: ViewFallbackProps) {
  return (
    <div
      role="status"
      aria-busy="true"
      className={cn(
        "flex flex-1 min-h-[8rem] items-center justify-center",
        className,
      )}
    >
      <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
    </div>
  );
}
