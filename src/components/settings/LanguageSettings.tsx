import { useId } from "react";
import { SegmentedControl } from "@/components/ui/segmented-control";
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
  const titleId = useId();

  return (
    <section className="space-y-2" data-settings-anchor="language">
      <header className="space-y-1">
        <h3 id={titleId} className="text-sm font-medium">
          {t("settings.language")}
        </h3>
        <p className="text-xs text-muted-foreground">
          {t("settings.languageHint")}
        </p>
      </header>
      <SegmentedControl
        labelledBy={titleId}
        value={value}
        onChange={onChange}
        options={SUPPORTED_LANGUAGES.map((language) => {
          // Every language is listed under its own name, so it can be
          // found whatever the current UI language is.
          const labelKey = LANGUAGE_LABEL_KEYS[language];
          return {
            value: language,
            lang: language,
            label: labelKey ? t(labelKey) : nativeLanguageName(language),
          };
        })}
      />
    </section>
  );
}
