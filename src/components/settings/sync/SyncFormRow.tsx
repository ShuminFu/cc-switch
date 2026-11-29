import type { ReactNode } from "react";
import { Info } from "lucide-react";

/** Label column + control, the layout every sync form row uses. */
export function SyncFormRow({
  label,
  hint,
  align = "center",
  children,
}: {
  label: ReactNode;
  /** Small secondary line under the label. */
  hint?: ReactNode;
  align?: "center" | "start";
  children: ReactNode;
}) {
  return (
    <div
      className={`flex gap-4 ${align === "start" ? "items-start" : "items-center"}`}
    >
      <label className="w-40 text-xs font-medium text-foreground shrink-0">
        {label}
        {hint && (
          <span className="block text-[10px] font-normal text-muted-foreground">
            {hint}
          </span>
        )}
      </label>
      {children}
    </div>
  );
}

/** Info line under a preset selector. */
export function SyncPresetHint({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-start gap-2 pl-44 text-xs text-muted-foreground">
      <Info className="h-3.5 w-3.5 shrink-0 mt-0.5" />
      <span>{children}</span>
    </div>
  );
}
