import { Sparkles } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { openOnboarding } from "@/components/ux/OnboardingWizard";

/** Re-run the first-run setup wizard (UX-02). */
export function OnboardingSettings() {
  const { t } = useTranslation();
  return (
    <section className="space-y-2" data-setting-id="onboarding">
      <header className="space-y-1">
        <h3 className="text-sm font-medium">
          {t("ux.onboarding.settingsTitle")}
        </h3>
        <p className="text-xs text-muted-foreground">
          {t("ux.onboarding.settingsHint")}
        </p>
      </header>
      <Button variant="outline" size="sm" onClick={openOnboarding}>
        <Sparkles className="h-4 w-4" aria-hidden="true" />
        {t("ux.onboarding.rerun")}
      </Button>
    </section>
  );
}
