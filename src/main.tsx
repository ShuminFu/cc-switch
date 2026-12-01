import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { DatabaseUpgrade } from "./components/DatabaseUpgrade";
import { UpdateProvider } from "./contexts/UpdateContext";
import "./index.css";
// 导入国际化配置
import i18n, { i18nReady } from "./i18n";
import { QueryClientProvider } from "@tanstack/react-query";
import { ThemeProvider } from "@/components/theme-provider";
import { queryClient } from "@/lib/query";
import { Toaster } from "@/components/ui/sonner";
import { safeListen } from "@/lib/safeListen";
import { systemApi } from "@/lib/api/system";
import { message } from "@tauri-apps/plugin-dialog";
import { exit } from "@tauri-apps/plugin-process";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { installGlobalErrorHandlers } from "@/lib/globalErrorHandlers";

// 未处理的 Promise 拒绝 / 全局错误：记录日志并提示（CCS-526）
installGlobalErrorHandlers();

// 根据平台添加 body class，便于平台特定样式
try {
  const ua = navigator.userAgent || "";
  const plat = (navigator.platform || "").toLowerCase();
  const isMac = /mac/i.test(ua) || plat.includes("mac");
  if (isMac) {
    document.body.classList.add("is-mac");
  }
} catch {
  // 忽略平台检测失败
}

// 配置加载错误payload类型
interface ConfigLoadErrorPayload {
  path?: string;
  error?: string;
  /** "db_version_too_new" 表示数据库版本过新，渲染应用内升级恢复界面 */
  kind?: string;
}

/**
 * 处理配置加载失败：显示错误消息并强制退出应用
 * 不给用户"取消"选项，因为配置损坏时应用无法正常运行
 */
async function handleConfigLoadError(
  payload: ConfigLoadErrorPayload | null,
): Promise<void> {
  await i18nReady.catch(() => undefined);
  const path = payload?.path ?? "~/.cc-switch/config.json";
  const detail = payload?.error ?? "Unknown error";

  await message(
    i18n.t("errors.configLoadFailedMessage", {
      path,
      detail,
    }),
    {
      title: i18n.t("errors.configLoadFailedTitle"),
      kind: "error",
    },
  );

  await exit(1);
}

// 监听后端的配置加载错误事件：仅提醒用户并强制退出，不修改任何配置文件
// listen() 返回 Promise，try/catch 捕获不到订阅失败；safeListen 记录并吞掉（CCS-530）
void safeListen<ConfigLoadErrorPayload | null>("configLoadError", (evt) =>
  handleConfigLoadError(evt.payload),
);

async function bootstrap() {
  // Translations are loaded on demand (CCS-529); wait for the active locale.
  try {
    await i18nReady;
  } catch (e) {
    console.error("Failed to load translations", e);
  }

  // The mini switcher window (CCS-729) renders only its palette; its code is
  // a separate chunk so the main window's startup bundle does not grow.
  if (
    new URLSearchParams(window.location.search).get("window") ===
    "mini-switcher"
  ) {
    const [{ MiniSwitcherRoot }, { loadFeatureLocale }] = await Promise.all([
      import("@/components/miniSwitcher/MiniSwitcherRoot"),
      import("@/i18n/featureLocales"),
    ]);
    await loadFeatureLocale("miniSwitcher");
    document.body.classList.add("mini-switcher");
    ReactDOM.createRoot(document.getElementById("root")!).render(
      <React.StrictMode>
        <QueryClientProvider client={queryClient}>
          <ThemeProvider defaultTheme="system" storageKey="cc-switch-theme">
            <MiniSwitcherRoot />
          </ThemeProvider>
        </QueryClientProvider>
      </React.StrictMode>,
    );
    return;
  }
  // 启动早期主动查询后端初始化错误，避免事件竞态
  try {
    const initError =
      (await systemApi.getInitError()) as ConfigLoadErrorPayload | null;
    if (initError && initError.kind === "db_version_too_new") {
      // 数据库版本过新：渲染应用内「升级应用」恢复界面，不进入正常 App
      ReactDOM.createRoot(document.getElementById("root")!).render(
        <React.StrictMode>
          <ThemeProvider defaultTheme="system" storageKey="cc-switch-theme">
            <DatabaseUpgrade payload={initError} />
            <Toaster />
          </ThemeProvider>
        </React.StrictMode>,
      );
      return;
    }
    if (initError && (initError.path || initError.error)) {
      await handleConfigLoadError(initError);
      // 注意：不会执行到这里，因为 exit(1) 会终止进程
      return;
    }
  } catch (e) {
    // 忽略拉取错误，继续渲染
    console.error("Failed to fetch init error", e);
  }

  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <QueryClientProvider client={queryClient}>
        <ThemeProvider defaultTheme="system" storageKey="cc-switch-theme">
          <UpdateProvider>
            <ErrorBoundary scope="app">
              <App />
            </ErrorBoundary>
            <Toaster />
          </UpdateProvider>
        </ThemeProvider>
      </QueryClientProvider>
    </React.StrictMode>,
  );
}

void bootstrap();
