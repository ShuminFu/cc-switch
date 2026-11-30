/**
 * Export a session transcript as Markdown / HTML / JSON (CCS-722). The
 * backend redacts API keys, tokens and credential headers before writing.
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Download } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  sessionTrashApi,
  type SessionExportFormat,
} from "@/lib/api/sessionTrash";
import type { SessionMeta } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";

const FORMATS: { format: SessionExportFormat; labelKey: string }[] = [
  { format: "markdown", labelKey: "sessionManager.export.markdown" },
  { format: "html", labelKey: "sessionManager.export.html" },
  { format: "json", labelKey: "sessionManager.export.json" },
];

export function SessionExportButton({ session }: { session: SessionMeta }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);

  const handleExport = async (format: SessionExportFormat) => {
    if (!session.sourcePath) return;
    setBusy(true);
    try {
      const path = await sessionTrashApi.exportSession({
        providerId: session.providerId,
        sessionId: session.sessionId,
        sourcePath: session.sourcePath,
        format,
        title: session.title ?? undefined,
        projectDir: session.projectDir ?? undefined,
      });
      if (path) {
        toast.success(t("sessionManager.export.success"), {
          description: path,
        });
      }
    } catch (error) {
      toast.error(t("sessionManager.export.failed"), {
        description: extractErrorMessage(error),
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          size="sm"
          variant="outline"
          className="gap-1.5"
          disabled={!session.sourcePath || busy}
          aria-label={t("sessionManager.export.button")}
        >
          <Download className="size-3.5" />
          <span className="hidden sm:inline">
            {t("sessionManager.export.button")}
          </span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuLabel className="max-w-64 text-xs font-normal text-muted-foreground">
          {t("sessionManager.export.redactionNote")}
        </DropdownMenuLabel>
        {FORMATS.map(({ format, labelKey }) => (
          <DropdownMenuItem
            key={format}
            onSelect={() => void handleExport(format)}
          >
            {t(labelKey)}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
