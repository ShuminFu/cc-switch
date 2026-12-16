import { lazy, Suspense } from "react";
import { useFirstRun } from "./useFirstRun";

// The wizard (with the add-provider flow it embeds) is shown once per install,
// so it is a separate chunk loaded only when it opens (CCS-094).
const LazyFirstRunWizardDialog = lazy(() =>
  import("./FirstRunWizard").then((module) => ({
    default: module.FirstRunWizardDialog,
  })),
);

/**
 * Guided first-run setup (DOCS-13). Opens automatically on a fresh install and
 * when `openFirstRunWizard()` is called; renders nothing (and loads nothing)
 * otherwise.
 */
export function FirstRunWizard() {
  const firstRun = useFirstRun();
  if (!firstRun.isOpen) return null;
  return (
    <Suspense fallback={null}>
      <LazyFirstRunWizardDialog firstRun={firstRun} />
    </Suspense>
  );
}
