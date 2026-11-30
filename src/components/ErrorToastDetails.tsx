import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Check, Copy, ExternalLink } from "lucide-react";
import { settingsApi } from "@/lib/api/settings";
import { copyText } from "@/lib/clipboard";
import { errorDocsUrl, errorReportText } from "@/lib/errors/errorCodes";

interface ErrorToastDetailsProps {
  code: string;
  /** Text copied for bug reports (title + description of the toast). */
  message: string;
  /** Original toast description, if any. */
  description?: ReactNode;
}

/**
 * DX-09: footer of an error toast: the stable error code, a "learn more"
 * link into the user manual and a copy button for bug reports.
 */
export function ErrorToastDetails({
  code,
  message,
  description,
}: ErrorToastDetailsProps) {
  const { t, i18n } = useTranslation();
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await copyText(errorReportText(code, message));
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard unavailable: the code stays visible in the toast.
    }
  };

  return (
    <div className="flex flex-col gap-1.5">
      {description ? <div>{description}</div> : null}
      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span className="text-muted-foreground">
          {t("errors.toast.code")}{" "}
          <code
            className="rounded bg-muted px-1 py-0.5 font-mono"
            data-testid="error-toast-code"
          >
            {code}
          </code>
        </span>
        <button
          type="button"
          className="inline-flex items-center gap-1 underline-offset-2 hover:underline"
          onClick={() => {
            void settingsApi.openExternal(errorDocsUrl(code, i18n.language));
          }}
        >
          <ExternalLink className="h-3 w-3" aria-hidden="true" />
          {t("errors.toast.learnMore")}
        </button>
        <button
          type="button"
          className="inline-flex items-center gap-1 underline-offset-2 hover:underline"
          onClick={() => {
            void handleCopy();
          }}
        >
          {copied ? (
            <Check className="h-3 w-3" aria-hidden="true" />
          ) : (
            <Copy className="h-3 w-3" aria-hidden="true" />
          )}
          {copied ? t("errors.toast.copied") : t("errors.toast.copy")}
        </button>
      </div>
    </div>
  );
}
