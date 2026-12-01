import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { agentConfigApi } from "@/lib/api/agentConfig";
import type { ClaudeStatusLineInfo } from "@/lib/api/agentConfig";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * OB-03: one-click Claude Code status line (`cc-switch-cli statusline`):
 * provider, session cost, today's spend and the nearest budget. Written
 * through the live-config overlay, so it is device-wide and survives
 * provider switches (it is not part of the provider's config).
 */
export function StatusLineToggle({ className }: { className?: string }) {
  const { t } = useTranslation();
  const [info, setInfo] = useState<ClaudeStatusLineInfo | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    agentConfigApi
      .statusLine()
      .then((next) => alive && setInfo(next))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  const toggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      const next = await agentConfigApi.setStatusLine(enabled);
      setInfo(next);
      toast.success(
        t(
          enabled
            ? "claudeConfig.statusLineInstalled"
            : "claudeConfig.statusLineRemoved",
        ),
        { closeButton: true },
      );
    } catch (error) {
      toast.error(
        t("claudeConfig.statusLineFailed", {
          detail: extractErrorMessage(error),
        }),
        { error },
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <label
      className={
        className ??
        "inline-flex items-center gap-2 text-sm text-muted-foreground cursor-pointer"
      }
      title={
        info
          ? t("claudeConfig.statusLineHint", { command: info.command })
          : undefined
      }
    >
      <input
        aria-label={t("claudeConfig.statusLine")}
        type="checkbox"
        checked={info?.installed ?? false}
        disabled={!info || busy}
        onChange={(e) => void toggle(e.target.checked)}
        className="w-4 h-4 text-blue-500 bg-white dark:bg-gray-800 border-border-default rounded focus:ring-blue-500 dark:focus:ring-blue-400 focus:ring-2"
      />
      <span>{t("claudeConfig.statusLine")}</span>
    </label>
  );
}
