import { Monitor, Moon, Sun } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import { useTranslation } from "react-i18next";
import { useTheme } from "@/components/theme-provider";

export function ThemeSettings() {
  const { t } = useTranslation();
  const { theme, setTheme } = useTheme();

  return (
    <section className="space-y-2" data-setting-id="theme">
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
      <HighContrastAndAccent />
    </section>
  );
}

const ACCENT_PRESETS = [
  "#3b82f6",
  "#6366f1",
  "#8b5cf6",
  "#ec4899",
  "#ef4444",
  "#f97316",
  "#eab308",
  "#22c55e",
  "#14b8a6",
  "#64748b",
];

/** UX-10: high-contrast toggle and accent colour picker. */
function HighContrastAndAccent() {
  const { t } = useTranslation();
  const { highContrast, setHighContrast, accent, setAccent } = useTheme();
  return (
    <div className="space-y-3 pt-2">
      <div
        className="flex items-center justify-between gap-3"
        data-setting-id="highContrast"
      >
        <div>
          <div className="text-sm font-medium">
            {t("settings.highContrast")}
          </div>
          <p className="text-xs text-muted-foreground">
            {t("settings.highContrastHint")}
          </p>
        </div>
        <Switch
          aria-label={t("settings.highContrast")}
          checked={highContrast}
          onCheckedChange={setHighContrast}
        />
      </div>
      <div className="space-y-1.5" data-setting-id="accentColor">
        <div className="text-sm font-medium">{t("settings.accentColor")}</div>
        <p className="text-xs text-muted-foreground">
          {t("settings.accentColorHint")}
        </p>
        <div
          className="flex flex-wrap items-center gap-2"
          role="radiogroup"
          aria-label={t("settings.accentColor")}
        >
          <button
            type="button"
            role="radio"
            aria-checked={accent === null}
            onClick={() => setAccent(null)}
            className={cn(
              "rounded-md border px-2 py-1 text-xs",
              accent === null
                ? "border-primary text-foreground"
                : "border-border text-muted-foreground",
            )}
          >
            {t("settings.accentDefault")}
          </button>
          {ACCENT_PRESETS.map((color) => (
            <button
              key={color}
              type="button"
              role="radio"
              aria-checked={accent === color}
              aria-label={color}
              title={color}
              onClick={() => setAccent(color)}
              className={cn(
                "size-6 rounded-full border-2",
                accent === color ? "border-foreground" : "border-transparent",
              )}
              style={{ backgroundColor: color }}
            />
          ))}
          <label className="flex items-center gap-1 text-xs text-muted-foreground">
            <input
              type="color"
              aria-label={t("settings.accentCustom")}
              value={accent ?? "#3b82f6"}
              onChange={(e) => setAccent(e.target.value)}
              className="size-6 cursor-pointer rounded border-0 bg-transparent p-0"
            />
            {t("settings.accentCustom")}
          </label>
        </div>
      </div>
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
