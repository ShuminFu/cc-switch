import { Contrast, Monitor, Moon, Rows3, Rows4, Sun } from "lucide-react";
import { ColorPicker } from "@/components/ColorPicker";
import { ToggleRow } from "@/components/ui/toggle-row";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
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

  return (
    <div className="space-y-6">
      <section className="space-y-2" data-settings-anchor="theme">
        <header className="space-y-1">
          <h3 className="text-sm font-medium">{t("settings.theme")}</h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.themeHint")}
          </p>
        </header>
        <div className="inline-flex gap-1 rounded-md border border-border-default bg-background p-1">
          <ThemeButton
            active={theme === "light"}
            onClick={() => setTheme("light")}
            icon={Sun}
          >
            {t("settings.themeLight")}
          </ThemeButton>
          <ThemeButton
            active={theme === "dark"}
            onClick={() => setTheme("dark")}
            icon={Moon}
          >
            {t("settings.themeDark")}
          </ThemeButton>
          <ThemeButton
            active={theme === "system"}
            onClick={() => setTheme("system")}
            icon={Monitor}
          >
            {t("settings.themeSystem")}
          </ThemeButton>
        </div>
      </section>
      <section className="space-y-2" data-settings-anchor="density">
        <header className="space-y-1">
          <h3 className="text-sm font-medium">{t("settings.density")}</h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.densityHint")}
          </p>
        </header>
        <div className="inline-flex gap-1 rounded-md border border-border-default bg-background p-1">
          <ThemeButton
            active={density === "comfortable"}
            onClick={() => setDensity("comfortable")}
            icon={Rows3}
          >
            {t("settings.densityComfortable")}
          </ThemeButton>
          <ThemeButton
            active={density === "compact"}
            onClick={() => setDensity("compact")}
            icon={Rows4}
          >
            {t("settings.densityCompact")}
          </ThemeButton>
        </div>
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
        <div
          className="inline-flex gap-1 rounded-md border border-border-default bg-background p-1"
          role="group"
          aria-label={t("settings.fontScale")}
        >
          {FONT_SCALES.map((scale) => (
            <Button
              key={scale}
              type="button"
              size="sm"
              variant={appearance.fontScale === scale ? "default" : "ghost"}
              aria-pressed={appearance.fontScale === scale}
              onClick={() => setAppearance({ fontScale: scale })}
              className="min-w-[64px]"
            >
              {`${Math.round(scale * 100)}%`}
            </Button>
          ))}
        </div>
      </section>
      <section className="space-y-2" data-settings-anchor="reducedMotion">
        <header className="space-y-1">
          <h3 className="text-sm font-medium">{t("settings.reducedMotion")}</h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.reducedMotionHint")}
          </p>
        </header>
        <div
          className="inline-flex gap-1 rounded-md border border-border-default bg-background p-1"
          role="group"
          aria-label={t("settings.reducedMotion")}
        >
          {REDUCED_MOTION_OPTIONS.map((option) => (
            <Button
              key={option}
              type="button"
              size="sm"
              variant={
                appearance.reducedMotion === option ? "default" : "ghost"
              }
              aria-pressed={appearance.reducedMotion === option}
              onClick={() => setAppearance({ reducedMotion: option })}
              className="min-w-[96px]"
            >
              {t(`settings.reducedMotionOptions.${option}`)}
            </Button>
          ))}
        </div>
      </section>
    </div>
  );
}

interface ThemeButtonProps {
  active: boolean;
  onClick: (event: React.MouseEvent<HTMLButtonElement>) => void;
  icon: React.ComponentType<{ className?: string }>;
  children: React.ReactNode;
}

function ThemeButton({
  active,
  onClick,
  icon: Icon,
  children,
}: ThemeButtonProps) {
  return (
    <Button
      type="button"
      onClick={onClick}
      size="sm"
      variant={active ? "default" : "ghost"}
      className={cn(
        "min-w-[96px] gap-1.5",
        active
          ? "shadow-sm"
          : "text-muted-foreground hover:text-foreground hover:bg-muted",
      )}
    >
      <Icon className="h-3.5 w-3.5" />
      {children}
    </Button>
  );
}
