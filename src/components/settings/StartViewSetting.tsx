import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Switch } from "@/components/ui/switch";
import { readStartView, writeStartView } from "@/lib/startView";

/** AX-05: open the home overview on start instead of the last view. */
export function StartViewSetting() {
  const { t } = useTranslation();
  const [home, setHome] = useState(() => readStartView() === "home");
  return (
    <div
      className="flex items-center justify-between gap-3"
      data-setting-id="startView"
    >
      <div>
        <div className="text-sm font-medium">
          {t("settings.display.startHome")}
        </div>
        <p className="text-xs text-muted-foreground">
          {t("settings.display.startHomeHint")}
        </p>
      </div>
      <Switch
        aria-label={t("settings.display.startHome")}
        checked={home}
        onCheckedChange={(on) => {
          writeStartView(on ? "home" : "last");
          setHome(on);
        }}
      />
    </div>
  );
}
