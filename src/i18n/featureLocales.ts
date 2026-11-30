/**
 * Feature locales: copy of lazily loaded features lives in
 * `features/<feature>/<lng>.json` and is fetched together with the feature's
 * chunk, so it does not count against the startup bundle (CCS-529). Keys
 * are merged into the default namespace; `pnpm check:i18n` checks them like
 * the main locale files.
 */
import i18n from "i18next";
import type { ResourceKey } from "i18next";

const loaders = import.meta.glob<{ default: ResourceKey }>(
  "./features/*/*.json",
) as Record<string, () => Promise<{ default: ResourceKey }>>;

const loadedFeatures = new Set<string>();
const loadedBundles = new Set<string>();
let listening = false;

async function loadBundle(feature: string, language: string): Promise<void> {
  const id = `${feature}/${language}`;
  if (loadedBundles.has(id)) return;
  const loader = loaders[`./features/${feature}/${language}.json`];
  if (!loader) return;
  const module = await loader();
  i18n.addResourceBundle(language, "translation", module.default, true, false);
  loadedBundles.add(id);
}

/** Loads a feature's copy for the current language and the fallback. */
export async function loadFeatureLocale(feature: string): Promise<void> {
  loadedFeatures.add(feature);
  if (!listening) {
    listening = true;
    i18n.on("languageChanged", (language) => {
      for (const name of loadedFeatures) {
        void loadBundle(name, language).catch(() => undefined);
      }
    });
  }
  const languages = new Set(["en", i18n.language].filter(Boolean));
  await Promise.all(
    [...languages].map((language) =>
      loadBundle(feature, language).catch(() => undefined),
    ),
  );
}

/** `React.lazy` factory that also loads the feature's copy. */
export function withFeatureLocale<T>(
  feature: string,
  load: () => Promise<T>,
): () => Promise<T> {
  return () =>
    Promise.all([load(), loadFeatureLocale(feature)]).then(
      ([module]) => module,
    );
}
