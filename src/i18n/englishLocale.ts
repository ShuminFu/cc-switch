/**
 * English copy on demand (CCS-1101). `pnpm check:i18n` keeps every locale
 * complete, so startup loads only the active language. English is loaded
 * when something needs it: the missing-key safety net, which also makes it
 * the fallback language, or the settings search matching English labels.
 */
import i18n from "i18next";
import { loadLocale } from "./languages";
import { extendLocale, mergeResources, trackLocaleLoad } from "./localeLoads";

let englishLoad: Promise<void> | null = null;

/** Adds the English main locale (and loaded feature copy) to the store. */
export function loadEnglishLocale(): Promise<void> {
  if (i18n.hasResourceBundle("en", "translation")) return Promise.resolve();
  englishLoad ??= trackLocaleLoad(
    (async () => {
      const pending = loadLocale("en");
      if (!pending) return;
      const [module, extras] = await Promise.all([pending, extendLocale("en")]);
      // Emits "added", which re-renders translated components.
      i18n.addResourceBundle(
        "en",
        "translation",
        mergeResources(module.default, extras),
        true,
        false,
      );
    })(),
  ).catch((error: unknown) => {
    englishLoad = null;
    console.warn("[i18n] Failed to load the English locale", error);
  });
  return englishLoad;
}

const fallbackLanguages = (): string[] => {
  const fallback = i18n.options.fallbackLng;
  return Array.isArray(fallback)
    ? fallback
    : typeof fallback === "string"
      ? [fallback]
      : [];
};

/** Languages whose feature copy is loaded besides the active one. */
export const extraFeatureLanguages = (): string[] =>
  fallbackLanguages().filter((language) => language !== i18n.language);

/** Makes English the fallback language and loads it. */
export async function enableEnglishFallback(): Promise<void> {
  if (fallbackLanguages().includes("en")) return;
  const alreadyLoaded = i18n.hasResourceBundle("en", "translation");
  i18n.options.fallbackLng = ["en"];
  await loadEnglishLocale();
  if (alreadyLoaded) {
    // Adds feature copy loaded since, and emits "added", re-rendering
    // components that showed a key before the fallback existed.
    const extras = await extendLocale("en");
    i18n.addResourceBundle(
      "en",
      "translation",
      mergeResources({}, extras),
      true,
      false,
    );
  }
}
