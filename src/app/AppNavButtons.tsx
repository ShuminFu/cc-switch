import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import {
  Book,
  Brain,
  Cpu,
  FolderOpen,
  History,
  KeyRound,
  LayoutDashboard,
  Shield,
  Wrench,
} from "lucide-react";
import type { AppId } from "@/lib/api";
import { McpIcon } from "@/components/BrandIcons";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { View } from "./views";

/** 一个导航按钮：跳转到视图，或执行动作（如打开 Hermes WebUI） */
export interface NavButtonSpec {
  key: string;
  titleKey: string;
  icon: ReactNode;
  target: { view: View } | { action: "openHermesWebUI" };
  /** 隐藏（带收起动画，保持布局稳定）；undefined 表示总是显示 */
  visible?: boolean;
}

const BASE_CLASS =
  "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5";

/** 按应用分组的工具按钮（纯数据，便于测试顺序与目标） */
export function navButtonsFor(
  activeApp: AppId,
  support: { skills: boolean; sessions: boolean },
): NavButtonSpec[] {
  if (activeApp === "hermes") {
    return [
      {
        key: "skills",
        titleKey: "skills.manage",
        icon: <Wrench className="w-4 h-4" />,
        target: { view: "skills" },
      },
      {
        key: "memory",
        titleKey: "hermes.memory.title",
        icon: <Brain className="w-4 h-4" />,
        target: { view: "hermesMemory" },
      },
      {
        key: "webui",
        titleKey: "hermes.webui.open",
        icon: <LayoutDashboard className="w-4 h-4" />,
        target: { action: "openHermesWebUI" },
      },
      {
        key: "mcp",
        titleKey: "mcp.title",
        icon: <McpIcon size={16} />,
        target: { view: "mcp" },
      },
    ];
  }
  if (activeApp === "openclaw") {
    return [
      {
        key: "workspace",
        titleKey: "workspace.manage",
        icon: <FolderOpen className="w-4 h-4" />,
        target: { view: "workspace" },
      },
      {
        key: "env",
        titleKey: "openclaw.env.title",
        icon: <KeyRound className="w-4 h-4" />,
        target: { view: "openclawEnv" },
      },
      {
        key: "tools",
        titleKey: "openclaw.tools.title",
        icon: <Shield className="w-4 h-4" />,
        target: { view: "openclawTools" },
      },
      {
        key: "agents",
        titleKey: "openclaw.agents.title",
        icon: <Cpu className="w-4 h-4" />,
        target: { view: "openclawAgents" },
      },
      {
        key: "sessions",
        titleKey: "sessionManager.title",
        icon: <History className="w-4 h-4" />,
        target: { view: "sessions" },
      },
    ];
  }
  return [
    {
      key: "skills",
      titleKey: "skills.manage",
      icon: <Wrench className="flex-shrink-0 w-4 h-4" />,
      target: { view: "skills" },
      visible: support.skills,
    },
    {
      key: "prompts",
      titleKey: "prompts.manage",
      icon: <Book className="w-4 h-4" />,
      target: { view: "prompts" },
    },
    {
      key: "sessions",
      titleKey: "sessionManager.title",
      icon: <History className="flex-shrink-0 w-4 h-4" />,
      target: { view: "sessions" },
      visible: support.sessions,
    },
    {
      key: "mcp",
      titleKey: "mcp.title",
      icon: <McpIcon size={16} />,
      target: { view: "mcp" },
    },
  ];
}

/** 动画分组 key：同组内切换应用不重播淡入 */
function groupKey(activeApp: AppId): string {
  return activeApp === "openclaw" ||
    activeApp === "hermes" ||
    activeApp === "grokbuild"
    ? activeApp
    : "default";
}

interface AppNavButtonsProps {
  activeApp: AppId;
  hasSkillsSupport: boolean;
  hasSessionSupport: boolean;
  onNavigate: (view: View) => void;
  onOpenHermesWebUI: () => void;
}

/** 供应商视图顶栏的应用工具按钮组（REF-20：自 App.tsx 拆出） */
export function AppNavButtons({
  activeApp,
  hasSkillsSupport,
  hasSessionSupport,
  onNavigate,
  onOpenHermesWebUI,
}: AppNavButtonsProps) {
  const { t } = useTranslation();
  const buttons = navButtonsFor(activeApp, {
    skills: hasSkillsSupport,
    sessions: hasSessionSupport,
  });
  return (
    <div className="flex items-center gap-1 p-1 bg-muted rounded-xl">
      <AnimatePresence mode="wait">
        <motion.div
          key={groupKey(activeApp)}
          className="flex items-center gap-1"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
        >
          {buttons.map((b) => (
            <Button
              key={b.key}
              variant="ghost"
              size="sm"
              onClick={() =>
                "view" in b.target
                  ? onNavigate(b.target.view)
                  : onOpenHermesWebUI()
              }
              className={
                b.visible === undefined
                  ? `${BASE_CLASS} w-8 px-2`
                  : cn(
                      BASE_CLASS,
                      "transition-all duration-200 ease-in-out overflow-hidden",
                      b.visible
                        ? "opacity-100 w-8 scale-100 px-2"
                        : "opacity-0 w-0 scale-75 pointer-events-none px-0 -ml-1",
                    )
              }
              title={t(b.titleKey)}
            >
              {b.icon}
            </Button>
          ))}
        </motion.div>
      </AnimatePresence>
    </div>
  );
}
