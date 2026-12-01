/**
 * The collapsible section frame of the OMO form (CCS-1211).
 */
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronRight, Plus } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { cn } from "@/lib/utils";

export function OmoSection({
  title,
  isOpen,
  onToggle,
  badge,
  action,
  maxHeightClass = "max-h-[5000px]",
  children,
}: {
  title: string;
  isOpen: boolean;
  onToggle: () => void;
  badge?: ReactNode | string;
  action?: ReactNode;
  maxHeightClass?: string;
  children: ReactNode;
}) {
  return (
    <div className="rounded-lg border border-border/60">
      <button
        type="button"
        className="flex items-center justify-between w-full py-2 px-3 text-left"
        onClick={onToggle}
      >
        <div className="flex items-center gap-2">
          {isOpen ? (
            <ChevronDown className="h-4 w-4 text-muted-foreground" />
          ) : (
            <ChevronRight className="h-4 w-4 text-muted-foreground" />
          )}
          <Label className="text-sm font-semibold cursor-pointer">
            {title}
          </Label>
          {typeof badge === "string" ? (
            <Badge variant="outline" className="text-[10px] h-5">
              {badge}
            </Badge>
          ) : (
            badge
          )}
        </div>
        {action && (
          <div role="presentation" onClick={(e) => e.stopPropagation()}>
            {action}
          </div>
        )}
      </button>
      <div
        className={cn(
          "overflow-hidden transition-all duration-200",
          isOpen ? `${maxHeightClass} opacity-100` : "max-h-0 opacity-0",
        )}
      >
        <div className="px-3 pb-3">{children}</div>
      </div>
    </div>
  );
}

export function OmoCustomAddButton({ onClick }: { onClick: () => void }) {
  const { t } = useTranslation();
  return (
    <Button
      type="button"
      variant="ghost"
      size="sm"
      className="h-6 text-xs"
      onClick={onClick}
    >
      <Plus className="h-3.5 w-3.5 mr-1" />
      {t("omo.custom")}
    </Button>
  );
}

export function OmoCustomDivider({ label }: { label: string }) {
  return (
    <div className="flex items-center gap-2 py-2">
      <div className="flex-1 border-t border-border/40" />
      <span className="text-[10px] text-muted-foreground">{label}</span>
      <div className="flex-1 border-t border-border/40" />
    </div>
  );
}
