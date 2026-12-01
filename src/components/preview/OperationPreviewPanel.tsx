/**
 * Dry run of an operation inside its review dialog (CCS-1303): the files
 * it would write (redacted diffs, revealable after a confirmation) and the
 * database rows it would add, change or remove. Nothing is written.
 * Copy lives in the `lifecycle` feature locale: load it through
 * `LazyOperationPreview` outside lifecycle views.
 */
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Database, FileDiff, Loader2 } from "lucide-react";
import { RevealSecretsToggle } from "@/components/common/RevealSecretsToggle";
import type { OperationPreview, PreviewOp } from "@/lib/api/providers";
import { operationPreviewOptions } from "@/lib/query/preview";
import { extractErrorMessage } from "@/utils/errorUtils";
import { PreviewFileList } from "./PreviewFileList";

type RowChange = OperationPreview["rows"][number];

const CHANGE_CLASS: Record<RowChange["change"], string> = {
  added: "text-emerald-600",
  removed: "text-destructive",
  changed: "text-amber-600",
};

function RowDiff({ rows }: { rows: RowChange[] }) {
  const { t } = useTranslation();
  return (
    <section className="space-y-1" aria-labelledby="operation-preview-rows">
      <h4
        id="operation-preview-rows"
        className="flex items-center gap-1 text-sm font-medium"
      >
        <Database className="h-4 w-4" />
        {t("operationPreview.rowsTitle", { count: rows.length })}
      </h4>
      <ul className="space-y-0.5 font-mono text-xs" data-testid="preview-rows">
        {rows.map((row) => (
          <li key={`${row.table}/${row.key}`} className="flex gap-2">
            <span className={CHANGE_CLASS[row.change]}>
              {t(`operationPreview.change.${row.change}`)}
            </span>
            <span className="text-muted-foreground">{row.table}</span>
            <span className="break-all">{row.key}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

export interface OperationPreviewPanelProps {
  op: PreviewOp;
  /** Off while the operation's inputs are incomplete. */
  enabled?: boolean;
}

export default function OperationPreviewPanel({
  op,
  enabled = true,
}: OperationPreviewPanelProps) {
  const { t } = useTranslation();
  // CCS-907: secrets are masked unless the user reveals them.
  const [reveal, setReveal] = useState(false);
  const preview = useQuery({
    ...operationPreviewOptions(op, reveal),
    enabled,
  });
  const data = preview.data;
  const files = data?.files.filter((file) => file.changed) ?? [];
  const empty =
    data && files.length === 0 && data.rows.length === 0 && !data.stopsProxy;

  return (
    <div
      className="space-y-3 rounded-md border border-border p-3"
      data-testid="operation-preview"
    >
      <div className="flex items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-sm font-semibold">
          <FileDiff className="h-4 w-4" />
          {t("operationPreview.title")}
        </h3>
        {files.length > 0 && (
          <RevealSecretsToggle revealed={reveal} onChange={setReveal} />
        )}
      </div>
      {preview.isLoading && enabled && (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 className="h-4 w-4 animate-spin" />
          {t("switchPreview.loading")}
        </p>
      )}
      {preview.error && (
        <p className="text-sm text-destructive" role="alert">
          {t("operationPreview.failed", {
            error: extractErrorMessage(preview.error),
          })}
        </p>
      )}
      {data?.stopsProxy && (
        <p className="flex items-start gap-1 text-sm text-amber-600">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          {t("operationPreview.stopsProxy")}
        </p>
      )}
      {data?.warnings.map((warning) => (
        <p key={warning} className="text-xs text-amber-600">
          {warning}
        </p>
      ))}
      {empty && (
        <p className="text-sm text-muted-foreground">
          {t("operationPreview.noChanges")}
        </p>
      )}
      <div className="max-h-[40vh] space-y-3 overflow-y-auto pr-1">
        <PreviewFileList files={files} />
        {data && data.rows.length > 0 && <RowDiff rows={data.rows} />}
      </div>
    </div>
  );
}
