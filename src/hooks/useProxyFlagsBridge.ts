import { useQueryClient } from "@tanstack/react-query";
import { useTauriEvent } from "./useTauriEvent";

export interface ProxyFlagsChangedPayload {
  appType?: string;
  proxyEnabled?: boolean;
  autoFailoverEnabled?: boolean;
  providerId?: string;
}

/**
 * 托盘的「Auto」项和托盘内切换供应商会直接修改代理/故障转移状态（启动代理、
 * 接管应用、开关自动故障转移、可能把当前供应商加入队列），随后 emit
 * `proxy-flags-changed`。这些查询不轮询，因此需要在此刷新，避免主界面开关
 * 显示过期状态。供应商列表由紧随其后的 `provider-switched` 事件负责刷新。
 */
export function useProxyFlagsBridge() {
  const queryClient = useQueryClient();

  useTauriEvent<ProxyFlagsChangedPayload | null | undefined>(
    "proxy-flags-changed",
    async (payload) => {
      const appType = payload?.appType;
      const scoped = (key: string) => (appType ? [key, appType] : [key]);

      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["proxyStatus"] }),
        queryClient.invalidateQueries({ queryKey: ["proxyTakeoverStatus"] }),
        // 托盘 Auto 会调用 set_takeover_for_app(app, true)，可能已修复接管漂移
        queryClient.invalidateQueries({ queryKey: ["proxyTakeoverHealth"] }),
        queryClient.invalidateQueries({
          queryKey: scoped("autoFailoverEnabled"),
        }),
        queryClient.invalidateQueries({ queryKey: scoped("failoverQueue") }),
        queryClient.invalidateQueries({
          queryKey: scoped("availableProvidersForFailover"),
        }),
      ]);
    },
  );
}
