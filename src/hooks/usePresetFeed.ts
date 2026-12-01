import { useEffect } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { presetFeedApi } from "@/lib/api/presetFeed";
import type { PresetFeedPayload } from "@/config/presetFeed";
import { useTauriEvent } from "./useTauriEvent";

export const presetFeedQueryKey = ["presetFeed"] as const;

/** Feed status (enabled, version, timestamps, verified payload). */
export function usePresetFeedStatus() {
  return useQuery({
    queryKey: presetFeedQueryKey,
    queryFn: presetFeedApi.getStatus,
    staleTime: Infinity,
  });
}

/**
 * Mounted once at the app root: merges the verified feed payload into the
 * bundled preset arrays (or restores them when updates are off) and refreshes
 * when the backend's daily check activates a newer feed.
 */
export function usePresetFeedBridge() {
  const queryClient = useQueryClient();
  const { data } = usePresetFeedStatus();
  const payload = (data?.payload ?? null) as PresetFeedPayload | null;

  useEffect(() => {
    if (data === undefined) return;
    let cancelled = false;
    void import("@/config/presetFeedApply").then(({ applyPresetFeed }) => {
      if (!cancelled) applyPresetFeed(payload);
    });
    return () => {
      cancelled = true;
    };
  }, [data, payload]);

  useTauriEvent("preset-feed-updated", () => {
    void queryClient.invalidateQueries({ queryKey: presetFeedQueryKey });
  });
}
