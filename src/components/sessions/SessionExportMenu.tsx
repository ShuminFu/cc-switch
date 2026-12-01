import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Download } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { sessionsApi, type SessionExportFormat } from "@/lib/api/sessions";
import type { SessionMeta } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";
import { formatSessionTitle } from "./utils";

/** FEAT-16: export the session (secrets redacted) as Markdown or JSON. */
export function SessionExportMenu({ session }: { session: SessionMeta }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);

  const exportAs = async (format: SessionExportFormat) => {
    if (!session.sourcePath) return;
    setBusy(true);
    try {
      const path = await sessionsApi.exportToFile({
        meta: {
          providerId: session.providerId,
          sessionId: session.sessionId,
          title: formatSessionTitle(session),
          projectDir: session.projectDir ?? null,
        },
        sourcePath: session.sourcePath,
        format,
      });
      if (path) {
        toast.success(t("sessionManager.export.done", { path }), {
          closeButton: true,
        });
      }
    } catch (error) {
      toast.error(
        t("sessionManager.export.failed", {
          error: extractErrorMessage(error) || String(error),
        }),
      );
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
        >
          <Download className="size-3.5" />
          <span className="hidden sm:inline">
            {t("sessionManager.export.button")}
          </span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onSelect={() => void exportAs("markdown")}>
          {t("sessionManager.export.markdown")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void exportAs("json")}>
          {t("sessionManager.export.json")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
