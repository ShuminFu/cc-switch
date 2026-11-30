import { QueryClient } from "@tanstack/react-query";

export const queryClient = new QueryClient({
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
