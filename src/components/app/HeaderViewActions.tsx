import type { ReactNode, RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Download, FolderArchive, History, Plus, Search } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import {
  getSkillsPageHeaderActions,
  type SkillsPageHandle,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import { useScanUnmanagedSkills } from "@/hooks/useSkills";
import type { View } from "@/hooks/useAppNavigation";

export interface HeaderViewActionRefs {
  promptPanelRef: RefObject<PromptPanelHandle | null>;
  mcpPanelRef: RefObject<UnifiedMcpPanelHandle | null>;
  skillsPageRef: RefObject<SkillsPageHandle | null>;
  unifiedSkillsPanelRef: RefObject<UnifiedSkillsPanelHandle | null>;
}

const ACTION_CLASS = "hover:bg-black/5 dark:hover:bg-white/5";

function ActionButton({
  onClick,
  icon,
  className = ACTION_CLASS,
  title,
  children,
}: {
  onClick: () => void;
  icon: ReactNode;
  className?: string;
  title?: string;
  children: ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={onClick}
      className={className}
      title={title}
    >
      {icon}
      {children}
    </Button>
  );
}

interface HeaderViewActionsProps extends HeaderViewActionRefs {
  currentView: View;
  skillsDiscoverySource: SkillsPageSource;
  onOpenSkillsDiscovery: () => void;
}

/** REF-14: the header buttons of the prompts / MCP / skills views. */
export function HeaderViewActions({
  currentView,
  promptPanelRef,
  mcpPanelRef,
  skillsPageRef,
  unifiedSkillsPanelRef,
  skillsDiscoverySource,
  onOpenSkillsDiscovery,
}: HeaderViewActionsProps) {
  const { t } = useTranslation();
  // 订阅未管理 Skill 的共享缓存（实际扫描由 UnifiedSkillsPanel 进入页面时触发）。
  // 这里 enabled 默认 false，仅用于「导入」按钮的绿点提示，不主动发起扫描。
  const { data: unmanagedSkills } = useScanUnmanagedSkills();
  const hasUnmanagedSkills = (unmanagedSkills?.length ?? 0) > 0;
  const iconClass = "w-4 h-4 mr-2";

  switch (currentView) {
    case "prompts":
      return (
        <ActionButton
          onClick={() => promptPanelRef.current?.openAdd()}
          icon={<Plus className={iconClass} />}
        >
          {t("prompts.add")}
        </ActionButton>
      );
    case "mcp":
      return (
        <>
          <ActionButton
            onClick={() => mcpPanelRef.current?.openImport()}
            icon={<Download className={iconClass} />}
          >
            {t("mcp.importExisting")}
          </ActionButton>
          <ActionButton
            onClick={() => mcpPanelRef.current?.openAdd()}
            icon={<Plus className={iconClass} />}
          >
            {t("mcp.addMcp")}
          </ActionButton>
        </>
      );
    case "skills":
      return (
        <>
          <ActionButton
            onClick={() =>
              unifiedSkillsPanelRef.current?.openRestoreFromBackup()
            }
            icon={<History className={iconClass} />}
          >
            {t("skills.restoreFromBackup.button")}
          </ActionButton>
          <ActionButton
            onClick={() => unifiedSkillsPanelRef.current?.openInstallFromZip()}
            icon={<FolderArchive className={iconClass} />}
          >
            {t("skills.installFromZip.button")}
          </ActionButton>
          <ActionButton
            onClick={() => unifiedSkillsPanelRef.current?.openImport()}
            icon={<Download className={iconClass} />}
            className={`relative ${ACTION_CLASS}`}
            title={
              hasUnmanagedSkills ? t("skills.unmanagedAvailable") : undefined
            }
          >
            {t("skills.import")}
            {hasUnmanagedSkills && (
              <span
                className="absolute top-1 right-1 h-2 w-2 rounded-full bg-green-500"
                aria-hidden="true"
              />
            )}
          </ActionButton>
          <ActionButton
            onClick={onOpenSkillsDiscovery}
            icon={<Search className={iconClass} />}
          >
            {t("skills.discover")}
          </ActionButton>
        </>
      );
    case "skillsDiscovery":
      return (
        <>
          {getSkillsPageHeaderActions(skillsDiscoverySource).map(
            ({ key, labelKey, Icon, execute }) => (
              <ActionButton
                key={key}
                onClick={() => execute(skillsPageRef.current)}
                icon={<Icon className={iconClass} />}
              >
                {t(labelKey)}
              </ActionButton>
            ),
          )}
        </>
      );
    default:
      return null;
  }
}
