/**
 * Redacted per-file diffs of a dry run (CCS-716, CCS-1303), shared by the
 * switch preview and the operation preview. Copy: `lifecycle` locale.
 */
import { useTranslation } from "react-i18next";
import { UnifiedDiffView } from "@/components/common/UnifiedDiffView";
import type { SwitchPreviewFile } from "@/lib/api/providers";

export function PreviewFileList({ files }: { files: SwitchPreviewFile[] }) {
  const { t } = useTranslation();
  return (
    <>
      {files.map((file) => (
        <section
          key={file.path}
          className="space-y-1"
          data-testid="preview-file"
        >
          <h4 className="break-all font-mono text-xs font-medium">
            {file.path}
            {!file.existed && (
              <span className="ml-2 text-emerald-600">
                {t("switchPreview.newFile")}
              </span>
            )}
            {file.deleted && (
              <span className="ml-2 text-destructive">
                {t("switchPreview.deletedFile")}
              </span>
            )}
          </h4>
          {file.diff ? (
            <UnifiedDiffView diff={file.diff} />
          ) : (
            <p className="text-xs text-muted-foreground">
              {t("switchPreview.binary")}
            </p>
          )}
        </section>
      ))}
    </>
  );
}
