import { useQuery } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";

export const APP_VERSION_QUERY_KEY = ["app", "version"] as const;

/**
 * The running app's own version (local `getVersion`, no network). Cached for
 * the whole session so remounting the About tab never flashes a spinner.
 */
export function useAppVersion() {
  const query = useQuery({
    queryKey: APP_VERSION_QUERY_KEY,
    queryFn: async (): Promise<string | null> => {
      try {
        return await getVersion();
      } catch (error) {
        console.error("[AboutSection] Failed to load app version", error);
        return null;
      }
    },
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });

  return {
    version: query.data ?? null,
    isLoadingVersion: query.isPending,
  };
}
