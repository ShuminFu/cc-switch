import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { useTranslation } from "react-i18next";
import {
  SUPPORTED_LANGUAGES,
  nativeLanguageName,
  type Language,
} from "@/i18n/languages";

/** Labels of the languages that predate CCS-734 (kept for continuity). */
const LANGUAGE_LABEL_KEYS: Record<string, string> = {
  zh: "settings.languageOptionChinese",
  "zh-TW": "settings.languageOptionTraditionalChinese",
  en: "settings.languageOptionEnglish",
  ja: "settings.languageOptionJapanese",
};

interface LanguageSettingsProps {
  value: Language;
  onChange: (value: Language) => void;
}

export function LanguageSettings({ value, onChange }: LanguageSettingsProps) {
  const { t } = useTranslation();

  return (
    <section className="space-y-2" data-settings-anchor="language">
      <header className="space-y-1">
        <h3 className="text-sm font-medium">{t("settings.language")}</h3>
        <p className="text-xs text-muted-foreground">
          {t("settings.languageHint")}
        </p>
      </header>
      <div className="inline-flex flex-wrap gap-1 rounded-md border border-border-default bg-background p-1">
        {SUPPORTED_LANGUAGES.map((language) => {
          // Every language is listed under its own name, so it can be
          // found whatever the current UI language is.
          const labelKey = LANGUAGE_LABEL_KEYS[language];
          return (
            <LanguageButton
              key={language}
              lang={language}
              active={value === language}
              onClick={() => onChange(language)}
            >
              {labelKey ? t(labelKey) : nativeLanguageName(language)}
            </LanguageButton>
          );
        })}
      </div>
    </section>
  );
}

interface LanguageButtonProps {
  active: boolean;
  lang: string;
  onClick: () => void;
  children: React.ReactNode;
}

function LanguageButton({
  active,
  lang,
  onClick,
  children,
}: LanguageButtonProps) {
  return (
    <Button
      type="button"
      onClick={onClick}
      size="sm"
      lang={lang}
      aria-pressed={active}
      variant={active ? "default" : "ghost"}
      className={cn(
        "min-w-[96px]",
        active
          ? "shadow-sm"
          : "text-muted-foreground hover:text-foreground hover:bg-muted",
      )}
    >
      {children}
    </Button>
  );
}
