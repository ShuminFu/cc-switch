/**
 * `React.lazy` for a view whose copy is in the `views` feature locale
 * (CCS-1103): the chunk and that copy load together, so the view never
 * renders raw keys. The locale code itself stays out of the startup chunk.
 */
import { lazy, type ComponentType } from "react";

// Same constraint as React.lazy.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function lazyView<T extends ComponentType<any>>(
  load: () => Promise<{ default: T }>,
) {
  return lazy(() =>
    Promise.all([
      load(),
      import("./featureLocales")
        .then(({ loadFeatureLocale, VIEWS_FEATURE }) =>
          loadFeatureLocale(VIEWS_FEATURE),
        )
        .catch(() => undefined),
    ]).then(([module]) => module),
  );
}
