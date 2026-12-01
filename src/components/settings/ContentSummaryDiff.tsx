import { useTranslation } from "react-i18next";
import {
  diffContentSummary,
  formatDelta,
  type ContentSummary,
} from "@/utils/contentSummary";

interface ContentSummaryDiffProps {
  current: ContentSummary | null | undefined;
  incoming: ContentSummary | null | undefined;
  currentLabel: string;
  incomingLabel: string;
}

/** Current vs backup / remote counts with deltas (DB-F1 / SYNC-F1). */
export function ContentSummaryDiff({
  current,
  incoming,
  currentLabel,
  incomingLabel,
}: ContentSummaryDiffProps) {
  const { t } = useTranslation();
  const rows = diffContentSummary(current, incoming);
  return (
    <table className="w-full text-xs" data-testid="content-summary-diff">
      <thead>
        <tr className="text-muted-foreground">
          <th className="py-1 text-left font-medium" />
          <th className="py-1 text-right font-medium">{currentLabel}</th>
          <th className="py-1 text-right font-medium">{incomingLabel}</th>
          <th className="py-1 text-right font-medium">
            {t("contentSummary.delta")}
          </th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row.key}>
            <td className="py-0.5">{t(`contentSummary.${row.key}`)}</td>
            <td className="py-0.5 text-right font-mono">{row.current}</td>
            <td className="py-0.5 text-right font-mono">{row.incoming}</td>
            <td
              className={`py-0.5 text-right font-mono ${
                row.delta < 0
                  ? "text-destructive"
                  : row.delta > 0
                    ? "text-emerald-600 dark:text-emerald-400"
                    : "text-muted-foreground"
              }`}
            >
              {formatDelta(row.delta)}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
