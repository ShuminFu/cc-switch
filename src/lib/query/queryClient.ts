import { QueryCache, QueryClient, type Query } from "@tanstack/react-query";
import i18n from "i18next";
import { toast } from "sonner";
import { extractErrorMessage } from "@/utils/errorUtils";

/** One toast id for all background failures, so a polling storm shows one toast. */
export const BACKGROUND_ERROR_TOAST_ID = "query-background-error";

/**
 * UX-01: a refetch failing while the view still shows earlier data is
 * otherwise invisible. First-load failures are rendered inline by
 * `QueryState`, so only queries that already had data report here, and all
 * of them share one de-duplicated toast. Opt out with
 * `meta: { silentBackgroundError: true }`.
 */
export function reportBackgroundQueryError(
  error: unknown,
  query: Pick<Query<unknown, unknown>, "state" | "meta">,
) {
  if (query.state.data === undefined) return;
  if (query.meta?.silentBackgroundError) return;
  toast.error(i18n.t("common.backgroundRefreshFailed"), {
    id: BACKGROUND_ERROR_TOAST_ID,
    description: extractErrorMessage(error) || undefined,
  });
}

export function createAppQueryClient() {
  return new QueryClient({
    queryCache: new QueryCache({ onError: reportBackgroundQueryError }),
    defaultOptions: {
      queries: {
        retry: 1,
        // PERF-11: no refetch storm on every focus / mount; queries that need
        // it opt in (`refetchOnWindowFocus: true`). Live data arrives through
        // invalidation (backend events) and explicit polling.
        refetchOnWindowFocus: false,
        staleTime: 30_000,
      },
      mutations: {
        retry: false,
      },
    },
  });
}

export const queryClient = createAppQueryClient();
