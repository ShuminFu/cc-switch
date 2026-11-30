import { useCallback, useState } from "react";
import { toast } from "@/lib/toast";
import type { Provider } from "@/types";
import { uxApi, type AppId, type LiveChangePreview } from "@/lib/api";
import { isReviewEnabled, setReviewEnabled } from "@/lib/reviewPrefs";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * Optional "review changes" step before a provider switch (UX-07). When the
 * preference is on, the backend dry-runs the switch with the real writers and
 * the user confirms the per-file diff before anything is written.
 */
export function useSwitchReview(
  appId: AppId,
  switchProvider: (provider: Provider) => void | Promise<unknown>,
) {
  const [enabled, setEnabledState] = useState(() => isReviewEnabled("switch"));
  const [pending, setPending] = useState<{
    provider: Provider;
    preview: LiveChangePreview;
  } | null>(null);

  const setEnabled = useCallback((value: boolean) => {
    setReviewEnabled("switch", value);
    setEnabledState(value);
  }, []);

  const requestSwitch = useCallback(
    async (provider: Provider) => {
      if (!isReviewEnabled("switch")) {
        await switchProvider(provider);
        return;
      }
      try {
        const preview = await uxApi.previewSwitch(appId, provider.id);
        if (preview.proxyManaged || preview.files.length === 0) {
          await switchProvider(provider);
          return;
        }
        setPending({ provider, preview });
      } catch (error) {
        toast.error(extractErrorMessage(error));
      }
    },
    [appId, switchProvider],
  );

  const confirm = useCallback(async () => {
    const current = pending;
    setPending(null);
    if (current) await switchProvider(current.provider);
  }, [pending, switchProvider]);

  const cancel = useCallback(() => setPending(null), []);

  return { enabled, setEnabled, pending, requestSwitch, confirm, cancel };
}
