import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Download } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { sessionsApi, type SessionExportFormat } from "@/lib/api/sessions";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import type { SessionMeta } from "@/types";
import { formatSessionTitle } from "./utils";

/** UX-12: export the selected session as Markdown or self-contained HTML. */
export function SessionExportMenu({ session }: { session: SessionMeta }) {
  const { t } = useTranslation();
  const [mask, setMask] = useState(true);
  const [busy, setBusy] = useState(false);

  const run = async (format: SessionExportFormat) => {
    if (!session.sourcePath) return;
    setBusy(true);
    try {
      const path = await sessionsApi.export({
        providerId: session.providerId,
        sessionId: session.sessionId,
        sourcePath: session.sourcePath,
        title: formatSessionTitle(session),
        projectDir: session.projectDir ?? null,
        format,
        mask,
      });
      if (path) {
        toast.success(t("sessionManager.export.done"), {
          description: path,
          closeButton: true,
        });
      }
    } catch (error) {
      toast.error(
        t("sessionManager.export.failed", {
          error: extractErrorMessage(error),
        }),
        { error },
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
          aria-label={t("sessionManager.export.title")}
        >
          <Download className="size-3.5" />
          <span className="hidden sm:inline">
            {t("sessionManager.export.title")}
          </span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onSelect={() => void run("markdown")}>
          {t("sessionManager.export.markdown")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void run("html")}>
          {t("sessionManager.export.html")}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem
          checked={mask}
          onCheckedChange={(checked) => setMask(Boolean(checked))}
          onSelect={(event) => event.preventDefault()}
        >
          {t("sessionManager.export.mask")}
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
