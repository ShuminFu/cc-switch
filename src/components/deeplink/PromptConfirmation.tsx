import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { DeepLinkImportRequest } from "../../lib/api/deeplink";
import { tryDecodeBase64Utf8 } from "../../lib/utils/base64";

export function PromptConfirmation({
  request,
}: {
  request: DeepLinkImportRequest;
}) {
  const { t } = useTranslation();

  // 与后端解码规则一致（标准/URL-safe、补齐 padding、严格 UTF-8）：
  // 预览即实际导入内容；解码失败时由对话框禁用导入按钮（DL-01）
  const decodedContent = useMemo(
    () => (request.content ? tryDecodeBase64Utf8(request.content) : null),
    [request.content],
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
        <label className="block text-sm font-medium text-muted-foreground">
          {t("deeplink.prompt.contentPreview")}
        </label>
        {decodedContent === null ? (
          <div
            role="alert"
            className="mt-1 rounded border border-destructive/50 bg-destructive/10 p-2 text-xs text-destructive"
          >
            {t("deeplink.prompt.decodeFailed")}
          </div>
        ) : (
          <>
            <pre
              // Scroll container: keyboard users need focus to scroll it (axe
              // scrollable-region-focusable), which this rule doesn't model.
              // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
              tabIndex={0}
              className="mt-1 max-h-80 overflow-auto bg-muted/50 p-2 rounded text-xs whitespace-pre-wrap border"
            >
              {decodedContent}
            </pre>
            <div className="mt-1 text-right text-[11px] text-muted-foreground">
              {t("deeplink.prompt.charCount", {
                count: decodedContent.length,
              })}
            </div>
          </>
        )}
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
