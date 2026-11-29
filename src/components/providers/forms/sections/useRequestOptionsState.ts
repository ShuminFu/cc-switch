import { useEffect, useState } from "react";
import { formatRequestOverrideObject } from "@/lib/requestOverrides";
import type { ProviderCategory } from "@/types";
import type { RequestOptionsState } from "../adapters/submitValues";
import type { ProviderFormInitialData } from "./types";

/**
 * Local-proxy request options of Claude and Codex providers: custom user
 * agent, header / body overrides and full-URL mode, reset whenever the
 * edited provider changes (CCS-213: moved out of ProviderForm).
 */
export function useRequestOptionsState(initialData: ProviderFormInitialData) {
  const meta = initialData?.meta;
  const [customUserAgent, setCustomUserAgent] = useState(
    () => meta?.customUserAgent ?? "",
  );
  const [headersOverride, setHeadersOverride] = useState(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.headers),
  );
  const [bodyOverride, setBodyOverride] = useState(() =>
    formatRequestOverrideObject(meta?.localProxyRequestOverrides?.body),
  );
  const [isFullUrl, setIsFullUrl] = useState(() => meta?.isFullUrl ?? false);

  useEffect(() => {
    const next = initialData?.meta;
    setCustomUserAgent(next?.customUserAgent ?? "");
    setHeadersOverride(
      formatRequestOverrideObject(next?.localProxyRequestOverrides?.headers),
    );
    setBodyOverride(
      formatRequestOverrideObject(next?.localProxyRequestOverrides?.body),
    );
    setIsFullUrl(next?.isFullUrl ?? false);
  }, [initialData]);

  return {
    customUserAgent,
    setCustomUserAgent,
    headersOverride,
    setHeadersOverride,
    bodyOverride,
    setBodyOverride,
    isFullUrl,
    setIsFullUrl,
    /** The state handed to the adapter on submit. */
    submitState: (category: ProviderCategory | undefined) =>
      ({
        category,
        customUserAgent,
        headersOverride,
        bodyOverride,
        isFullUrl,
      }) satisfies RequestOptionsState,
  };
}
