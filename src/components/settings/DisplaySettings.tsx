import { Minus, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { useDisplayPrefs } from "@/components/DisplayPrefsProvider";
import {
  ZOOM_DEFAULT,
  ZOOM_MAX,
  ZOOM_MIN,
  stepZoom,
  type MotionPreference,
} from "@/lib/displayPrefs";
import { StartViewSetting } from "./StartViewSetting";

const MOTION_OPTIONS: Array<{ value: MotionPreference; labelKey: string }> = [
  { value: "system", labelKey: "settings.display.motionSystem" },
  { value: "reduce", labelKey: "settings.display.motionReduce" },
  { value: "full", labelKey: "settings.display.motionFull" },
];

const percent = (zoom: number) => `${Math.round(zoom * 100)}%`;

/** AX-01 / AX-02 / AX-05: motion, interface zoom and start view (per device). */
export function DisplaySettings() {
  const { t } = useTranslation();
  const { motion, setMotion, zoom, setZoom } = useDisplayPrefs();

  return (
    <section className="space-y-4">
      <div className="space-y-1.5" data-setting-id="reduceMotion">
        <div className="text-sm font-medium">
          {t("settings.display.motion")}
        </div>
        <p className="text-xs text-muted-foreground">
          {t("settings.display.motionHint")}
        </p>
        <div
          className="inline-flex gap-1 rounded-md border border-border-default bg-background p-1"
          role="radiogroup"
          aria-label={t("settings.display.motion")}
        >
          {MOTION_OPTIONS.map((option) => (
            <Button
              key={option.value}
              type="button"
              size="sm"
              role="radio"
              aria-checked={motion === option.value}
              variant={motion === option.value ? "default" : "ghost"}
              className={cn(
                "min-w-[88px]",
                motion !== option.value &&
                  "text-muted-foreground hover:text-foreground hover:bg-muted",
              )}
              onClick={() => setMotion(option.value)}
            >
              {t(option.labelKey)}
            </Button>
          ))}
        </div>
      </div>

      <div className="space-y-1.5" data-setting-id="uiZoom">
        <div className="text-sm font-medium">{t("settings.display.zoom")}</div>
        <p className="text-xs text-muted-foreground">
          {t("settings.display.zoomHint")}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            size="icon"
            variant="outline"
            className="h-8 w-8"
            aria-label={t("settings.display.zoomOut")}
            disabled={zoom <= ZOOM_MIN}
            onClick={() => setZoom(stepZoom(zoom, -1))}
          >
            <Minus className="h-3.5 w-3.5" />
          </Button>
          <input
            type="range"
            min={ZOOM_MIN * 100}
            max={ZOOM_MAX * 100}
            step={10}
            value={Math.round(zoom * 100)}
            aria-label={t("settings.display.zoom")}
            aria-valuetext={percent(zoom)}
            onChange={(e) => setZoom(Number(e.target.value) / 100)}
            className="w-40 accent-[hsl(var(--primary))]"
          />
          <Button
            type="button"
            size="icon"
            variant="outline"
            className="h-8 w-8"
            aria-label={t("settings.display.zoomIn")}
            disabled={zoom >= ZOOM_MAX}
            onClick={() => setZoom(stepZoom(zoom, 1))}
          >
            <Plus className="h-3.5 w-3.5" />
          </Button>
          <span
            className="w-12 text-sm tabular-nums"
            data-testid="ui-zoom-value"
          >
            {percent(zoom)}
          </span>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={zoom === ZOOM_DEFAULT}
            onClick={() => setZoom(ZOOM_DEFAULT)}
          >
            {t("settings.display.zoomReset")}
          </Button>
        </div>
      </div>

      <StartViewSetting />
    </section>
  );
}
