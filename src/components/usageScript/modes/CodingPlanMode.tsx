import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { CODING_PLAN_PROVIDERS } from "@/config/codingPlanProviders";

interface CodingPlanModeProps {
  codingPlanProvider: string | undefined;
  onSelect: (providerId: string) => void;
}

/** Coding Plan template: pick which coding-plan vendor to query. */
export function CodingPlanMode({
  codingPlanProvider,
  onSelect,
}: CodingPlanModeProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-3 border-t border-white/10 pt-3">
      <p className="text-sm text-muted-foreground">
        {t("usageScript.tokenPlanHint")}
      </p>
      <div className="flex gap-2 flex-wrap">
        {CODING_PLAN_PROVIDERS.map((cp) => (
          <Button
            key={cp.id}
            type="button"
            variant={codingPlanProvider === cp.id ? "default" : "outline"}
            size="sm"
            className={cn(
              "rounded-lg border",
              codingPlanProvider === cp.id
                ? "shadow-sm"
                : "bg-background text-muted-foreground hover:bg-accent hover:text-accent-foreground",
            )}
            onClick={() => onSelect(cp.id)}
          >
            {cp.label}
          </Button>
        ))}
      </div>
    </div>
  );
}
