/**
 * Lazy mount point of the preset pack gallery (CCS-735), so its code is
 * only loaded when the accordion item is opened.
 */
import { lazy, Suspense } from "react";

const PackGallerySection = lazy(() => import("./PackGallerySection"));

export function PackGallerySlot() {
  return (
    <Suspense fallback={null}>
      <PackGallerySection />
    </Suspense>
  );
}
