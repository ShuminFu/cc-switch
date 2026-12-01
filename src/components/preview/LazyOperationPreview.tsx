/**
 * The operation preview with its copy (`lifecycle` feature locale), loaded
 * on first use, for review dialogs outside the lifecycle views (CCS-1303).
 */
import { lazy, Suspense } from "react";
import { withFeatureLocale } from "@/i18n/featureLocales";
import type { OperationPreviewPanelProps } from "./OperationPreviewPanel";

const OperationPreviewPanel = lazy(
  withFeatureLocale("lifecycle", () => import("./OperationPreviewPanel")),
);

export function LazyOperationPreview(props: OperationPreviewPanelProps) {
  return (
    <Suspense fallback={null}>
      <OperationPreviewPanel {...props} />
    </Suspense>
  );
}
