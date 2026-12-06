import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { DeepLinkImportRequest } from "../../lib/api/deeplink";
import { decodeBase64Utf8 } from "../../lib/utils/base64";

export function PromptConfirmation({
  request,
}: {
  request: DeepLinkImportRequest;
}) {
  const { t } = useTranslation();

  const decodedContent = useMemo(() => {
    if (!request.content) return "";
    return decodeBase64Utf8(request.content);
  }, [request.content]);
  // Count code points, not UTF-16 units, so emoji/CJK are counted once.
  const charCount = useMemo(
    () => Array.from(decodedContent).length,
    [decodedContent],
  );

  return (
    <div className="space-y-4">
      <h3 className="text-lg font-semibold">{t("deeplink.prompt.title")}</h3>

      <div>
        <label className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.prompt.app")}
        </label>
        <div className="mt-1 text-sm capitalize">{request.app}</div>
      </div>

      <div>
        <label className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.prompt.name")}
        </label>
        <div className="mt-1 text-sm">{request.name}</div>
      </div>

      {request.description && (
        <div>
          <label className="block text-sm font-medium text-muted-foreground">
            {t("deeplink.prompt.description")}
          </label>
          <div className="mt-1 text-sm">{request.description}</div>
        </div>
      )}

      <div>
        <div className="flex items-baseline justify-between gap-2">
          <label className="block text-sm font-medium text-muted-foreground">
            {t("deeplink.prompt.contentPreview")}
          </label>
          <span
            className="text-xs text-muted-foreground"
            data-testid="prompt-length"
          >
            {t("deeplink.prompt.length", { count: charCount })}
          </span>
        </div>
        {/* The full content is written to CLAUDE.md/AGENTS.md, so show all of it */}
        <pre
          className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap break-words bg-muted/50 p-2 rounded text-xs border"
          data-testid="prompt-content"
        >
          {decodedContent}
        </pre>
      </div>

      {request.enabled && (
        <div className="text-yellow-600 dark:text-yellow-500 text-sm flex items-center gap-2">
          <span>⚠️</span>
          <span>{t("deeplink.prompt.enabledWarning")}</span>
        </div>
      )}
    </div>
  );
}
