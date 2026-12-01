import { useId } from "react";
import { Contrast, Monitor, Moon, Rows3, Rows4, Sun } from "lucide-react";
import { ColorPicker } from "@/components/ColorPicker";
import { ToggleRow } from "@/components/ui/toggle-row";
import { Button } from "@/components/ui/button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { useTranslation } from "react-i18next";
import {
  FONT_SCALES,
  useTheme,
  type ReducedMotion,
} from "@/components/theme-provider";

/** Accent presets (CCS-732); each passes 4.5:1 with its text colour. */
const ACCENT_PRESETS = [
  "#0073E6",
  "#6366F1",
  "#7C3AED",
  "#DB2777",
  "#DC2626",
  "#EA580C",
  "#CA8A04",
  "#16A34A",
  "#0D9488",
  "#0891B2",
  "#475569",
  "#111827",
];

const REDUCED_MOTION_OPTIONS: ReducedMotion[] = ["system", "always", "never"];

export function ThemeSettings() {
  const { t } = useTranslation();
  const { theme, setTheme, density, setDensity, appearance, setAppearance } =
    useTheme();
  const themeId = useId();
  const densityId = useId();

  return (
    <div className="space-y-6">
      <section className="space-y-2" data-settings-anchor="theme">
        <header className="space-y-1">
          <h3 id={themeId} className="text-sm font-medium">
            {t("settings.theme")}
          </h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.themeHint")}
          </p>
        </header>
        <SegmentedControl
          labelledBy={themeId}
          value={theme}
          onChange={setTheme}
          options={[
            { value: "light", label: t("settings.themeLight"), icon: Sun },
            { value: "dark", label: t("settings.themeDark"), icon: Moon },
            {
              value: "system",
              label: t("settings.themeSystem"),
              icon: Monitor,
            },
          ]}
        />
      </section>
      <section className="space-y-2" data-settings-anchor="density">
        <header className="space-y-1">
          <h3 id={densityId} className="text-sm font-medium">
            {t("settings.density")}
          </h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.densityHint")}
          </p>
        </header>
        <SegmentedControl
          labelledBy={densityId}
          value={density}
          onChange={setDensity}
          options={[
            {
              value: "comfortable",
              label: t("settings.densityComfortable"),
              icon: Rows3,
            },
            {
              value: "compact",
              label: t("settings.densityCompact"),
              icon: Rows4,
            },
          ]}
        />
      </section>
      <section className="space-y-2" data-settings-anchor="accent">
        <header className="space-y-1">
          <h3 className="text-sm font-medium">{t("settings.accent")}</h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.accentHint")}
          </p>
        </header>
        <div className="max-w-sm">
          <ColorPicker
            label={t("settings.accent")}
            value={appearance.accent ?? ACCENT_PRESETS[0]}
            presets={ACCENT_PRESETS}
            onValueChange={(accent) => setAppearance({ accent })}
          />
        </div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={appearance.accent === null}
          onClick={() => setAppearance({ accent: null })}
        >
          {t("settings.accentReset")}
        </Button>
      </section>
      <ToggleRow
        anchor="highContrast"
        icon={<Contrast className="h-4 w-4" />}
        title={t("settings.highContrast")}
        description={t("settings.highContrastHint")}
        checked={appearance.highContrast}
        onCheckedChange={(highContrast) => setAppearance({ highContrast })}
      />
      <section className="space-y-2" data-settings-anchor="fontScale">
        <header className="space-y-1">
          <h3 className="text-sm font-medium">{t("settings.fontScale")}</h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.fontScaleHint")}
          </p>
        </header>
        <SegmentedControl
          label={t("settings.fontScale")}
          value={appearance.fontScale}
          onChange={(fontScale) => setAppearance({ fontScale })}
          itemClassName="min-w-[64px]"
          options={FONT_SCALES.map((scale) => ({
            value: scale,
            label: `${Math.round(scale * 100)}%`,
          }))}
        />
      </section>
      <section className="space-y-2" data-settings-anchor="reducedMotion">
        <header className="space-y-1">
          <h3 className="text-sm font-medium">{t("settings.reducedMotion")}</h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.reducedMotionHint")}
          </p>
        </header>
        <SegmentedControl
          label={t("settings.reducedMotion")}
          value={appearance.reducedMotion}
          onChange={(reducedMotion) => setAppearance({ reducedMotion })}
          options={REDUCED_MOTION_OPTIONS.map((option) => ({
            value: option,
            label: t(`settings.reducedMotionOptions.${option}`),
          }))}
        />
      </section>
    </div>
  );
}
