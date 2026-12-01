/**
 * Feature locales: copy of lazily loaded features lives in
 * `features/<feature>/<lng>.json` and is fetched together with the feature's
 * chunk, so it does not count against the startup bundle (CCS-529). Keys
 * are merged into the default namespace; `pnpm check:i18n` checks them like
 * the main locale files.
 *
 * Only the active language is loaded (CCS-1101), plus English once it is
 * the fallback. When the language changes, the copy of loaded features is
 * merged into the new language's bundle before the switch (via the locale
 * backend), or added right after it for a language loaded earlier; either
 * way translated components re-render (CCS-1034).
 */
import i18n from "i18next";
import type { ResourceKey } from "i18next";
import { extraFeatureLanguages } from "./englishLocale";
import { setLocaleExtension, trackLocaleLoad } from "./localeLoads";

const loaders = import.meta.glob<{ default: ResourceKey }>(
  "./features/*/*.json",
) as Record<string, () => Promise<{ default: ResourceKey }>>;

const loadedFeatures = new Set<string>();
const loadedBundles = new Set<string>();
let listening = false;

async function readBundle(
  feature: string,
  language: string,
): Promise<ResourceKey | null> {
  const loader = loaders[`./features/${feature}/${language}.json`];
  if (!loader) return null;
  return (await loader()).default;
}

async function loadBundle(feature: string, language: string): Promise<void> {
  const id = `${feature}/${language}`;
  if (loadedBundles.has(id)) return;
  const bundle = await readBundle(feature, language);
  if (!bundle) return;
  i18n.addResourceBundle(language, "translation", bundle, true, false);
  loadedBundles.add(id);
}

/** Bundles of every loaded feature for a language the backend is loading. */
async function bundlesFor(language: string): Promise<ResourceKey[]> {
  const bundles = await Promise.all(
    [...loadedFeatures].map(async (feature) => {
      const bundle = await readBundle(feature, language).catch(() => null);
      if (bundle) loadedBundles.add(`${feature}/${language}`);
      return bundle;
    }),
  );
  return bundles.filter((bundle): bundle is ResourceKey => bundle !== null);
}

function listen() {
  if (listening) return;
  listening = true;
  setLocaleExtension(bundlesFor);
  i18n.on("languageChanged", (language) => {
    for (const name of loadedFeatures) {
      void trackLocaleLoad(loadBundle(name, language)).catch(() => undefined);
    }
  });
}

/** Loads a feature's copy for the current language (and the fallback). */
export async function loadFeatureLocale(feature: string): Promise<void> {
  loadedFeatures.add(feature);
  listen();
  const languages = new Set(
    [i18n.language, ...extraFeatureLanguages()].filter(Boolean),
  );
  await Promise.all(
    [...languages].map((language) =>
      trackLocaleLoad(loadBundle(feature, language)).catch(() => undefined),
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
