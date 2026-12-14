import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import type { ProviderCategory, ProviderMeta } from "@/types";
import {
  buildLocalProxyRequestOverrides,
  formatRequestOverrideObject,
} from "@/lib/requestOverrides";

/**
 * Custom User-Agent and local-proxy request overrides, shared by the Claude
 * and Codex editors (only applied to non-official providers).
 */
export function useRequestOverridesState(
  initialMeta: ProviderMeta | undefined,
  category: ProviderCategory | undefined,
) {
  const { t } = useTranslation();
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => initialMeta?.customUserAgent ?? "",
  );
  const [headersOverride, setHeadersOverride] = useState<string>(() =>
    formatRequestOverrideObject(
      initialMeta?.localProxyRequestOverrides?.headers,
    ),
  );
  const [bodyOverride, setBodyOverride] = useState<string>(() =>
    formatRequestOverrideObject(initialMeta?.localProxyRequestOverrides?.body),
  );

  useEffect(() => {
    setCustomUserAgent(initialMeta?.customUserAgent ?? "");
    setHeadersOverride(
      formatRequestOverrideObject(
        initialMeta?.localProxyRequestOverrides?.headers,
      ),
    );
    setBodyOverride(
      formatRequestOverrideObject(
        initialMeta?.localProxyRequestOverrides?.body,
      ),
    );
  }, [initialMeta]);

  const applies = category !== "official";

  /**
   * Parsed overrides for submit. Returns null (after reporting the error) when
   * the JSON is invalid; `{}` when overrides do not apply to this category.
   */
  const buildOverrides = () => {
    const result = applies
      ? buildLocalProxyRequestOverrides(headersOverride, bodyOverride)
      : {};
    if (result.error) {
      toast.error(
        t("providerForm.localProxyRequestOverridesInvalid", {
          defaultValue: `本地代理请求覆盖格式错误：${result.error}`,
          error: result.error,
        }),
      );
      return null;
    }
    return result;
  };

  return {
    customUserAgent,
    setCustomUserAgent,
    headersOverride,
    setHeadersOverride,
    bodyOverride,
    setBodyOverride,
    buildOverrides,
  };
}
