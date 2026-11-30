import { MutationCache, QueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import i18n from "i18next";
import { extractErrorMessage } from "@/utils/errorUtils";

declare module "@tanstack/react-query" {
  interface Register {
    mutationMeta: {
      /**
       * Show a generic error toast when the mutation fails and has no
       * `onError` of its own. Use for mutations fired with `mutate()`
       * (fire-and-forget); `mutateAsync` callers report errors themselves.
       */
      toastOnError?: boolean;
    };
  }
}

/**
 * Global hook for failed mutations (FE-05): every failure is logged, and
 * mutations that opt in with `meta.toastOnError` (and have no own `onError`)
 * get a toast instead of failing silently.
 */
export const mutationCache = new MutationCache({
  onError: (error, _variables, _context, mutation) => {
    console.error(
      "[mutation] failed",
      mutation.options.mutationKey ?? "",
      error,
    );
    if (mutation.options.onError || !mutation.meta?.toastOnError) return;
    const detail = extractErrorMessage(error);
    toast.error(i18n.t("common.operationFailed"), {
      description: detail || undefined,
    });
  },
});

export const queryClient = new QueryClient({
  mutationCache,
  defaultOptions: {
    queries: {
      retry: 1,
      refetchOnWindowFocus: true,
      // FE-06: a short stale window avoids refetching (and resetting open
      // forms) on every window focus while still keeping data fresh.
      staleTime: 30_000,
    },
    mutations: {
      retry: false,
    },
  },
});
