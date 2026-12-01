import { useTranslation } from "react-i18next";
import { ArrowLeft, BarChart2, Settings } from "lucide-react";
import type { AppId } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { UpdateBadge } from "@/components/UpdateBadge";
import { cn } from "@/lib/utils";
import { backTarget, viewTitle, type View } from "./views";

/** 设置页可直接打开的标签 */
export type SettingsTab =
  | "general"
  | "proxy"
  | "auth"
  | "advanced"
  | "usage"
  | "doctor"
  | "about";

interface HeaderTitleProps {
  currentView: View;
  sharedFeatureApp: AppId;
  /** 代理接管中：品牌名显示为绿色，并显示用量入口 */
  takeoverActive: boolean;
  proxyRunning: boolean;
  onNavigate: (view: View) => void;
  onOpenSettings: (tab: SettingsTab) => void;
}

/**
 * 顶栏左侧：二级视图显示返回按钮与标题；供应商视图显示品牌、设置、更新徽标与用量入口
 * （REF-20：自 App.tsx 拆出）。
 */
export function HeaderTitle({
  currentView,
  sharedFeatureApp,
  takeoverActive,
  proxyRunning,
  onNavigate,
  onOpenSettings,
}: HeaderTitleProps) {
  const { t } = useTranslation();
  if (currentView !== "providers") {
    return (
      <div className="flex items-center gap-2">
        <Button
          aria-label={t("a11y.back")}
          variant="outline"
          size="icon"
          onClick={() => onNavigate(backTarget(currentView))}
          className="mr-2 rounded-lg"
        >
          <ArrowLeft className="w-4 h-4" />
        </Button>
        <h1 className="text-lg font-semibold">
          {viewTitle(currentView, t, sharedFeatureApp)}
        </h1>
      </div>
    );
  }
  return (
    <div className="flex items-center gap-2">
      <div className="relative inline-flex items-center">
        <a
          href="https://ccswitch.io"
          target="_blank"
          rel="noreferrer"
          className={cn(
            "text-xl font-semibold transition-colors",
            proxyRunning && takeoverActive
              ? "text-emerald-500 hover:text-emerald-600 dark:text-emerald-400 dark:hover:text-emerald-300"
              : "text-blue-500 hover:text-blue-600 dark:text-blue-400 dark:hover:text-blue-300",
          )}
        >
          CC Switch
        </a>
      </div>
      <Button
        variant="ghost"
        size="icon"
        onClick={() => onOpenSettings("general")}
        title={t("common.settings")}
        className="hover:bg-black/5 dark:hover:bg-white/5"
      >
        <Settings className="w-4 h-4" />
      </Button>
      <UpdateBadge onClick={() => onOpenSettings("about")} />
      {takeoverActive && (
        <Button
          variant="ghost"
          size="icon"
          onClick={() => onOpenSettings("usage")}
          title={t("usage.title", {
            defaultValue: "使用统计",
          })}
          className="hover:bg-black/5 dark:hover:bg-white/5"
        >
          <BarChart2 className="w-4 h-4" />
        </Button>
      )}
    </div>
  );
}
