import { QueryClient } from "@tanstack/react-query";

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      retry: 1,
      // REF-03：聚焦窗口时只重取超过 30 秒的数据，避免每次切回窗口都触发
      // 几十个 IPC 查询；mutation 的 invalidate 不受 staleTime 影响，仍立即刷新。
      // 需要即时反映外部改动的查询（如供应商列表，可能被托盘 / CLI 修改）
      // 单独设置 staleTime: 0。
      refetchOnWindowFocus: true,
      staleTime: 30_000,
    },
    mutations: {
      retry: false,
    },
  },
});
