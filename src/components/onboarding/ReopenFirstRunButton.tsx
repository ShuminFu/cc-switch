import { useTranslation } from "react-i18next";
import { Sparkles } from "lucide-react";
import { Button } from "@/components/ui/button";
import { openFirstRunWizard } from "./useFirstRun";

/** Small button that re-opens the setup wizard (used in Settings → About). */
export function ReopenFirstRunButton({ className }: { className?: string }) {
  const { t } = useTranslation();
  return (
    <Button
      type="button"
      variant="outline"
      size="sm"
      className={className ?? "h-8 gap-1.5 text-xs"}
      onClick={openFirstRunWizard}
    >
      <Sparkles className="h-3.5 w-3.5" />
      {t("onboarding.reopen", { defaultValue: "Setup guide" })}
    </Button>
  );
}
