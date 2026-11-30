import { QueryClient } from "@tanstack/react-query";
import { createMutationCache } from "./mutationErrors";

/** The app's query client; failed mutations are reported globally (CCS-615). */
export function createQueryClient() {
  return new QueryClient({
    mutationCache: createMutationCache(),
    defaultOptions: {
      queries: {
        retry: 1,
        refetchOnWindowFocus: true,
        // Backend state changes arrive as events (CCS-527); avoid refetch storms.
        staleTime: 10_000,
      },
      mutations: {
        retry: false,
      },
    },
  });
}

export const queryClient = createQueryClient();
