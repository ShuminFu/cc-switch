import type { ReactNode, RefObject } from "react";
import { useTranslation } from "react-i18next";
import {
  Download,
  FolderArchive,
  Globe,
  History,
  KeyRound,
  Plus,
  Search,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  getSkillsPageHeaderActions,
  type SkillsPageHandle,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import type { View } from "./views";

const GHOST = "hover:bg-black/5 dark:hover:bg-white/5";

function ToolbarButton({
  onClick,
  icon,
  label,
  className = GHOST,
  title,
  children,
}: {
  onClick: () => void;
  icon: ReactNode;
  label: string;
  className?: string;
  title?: string;
  children?: ReactNode;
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
      {label}
      {children}
    </Button>
  );
}

interface ViewToolbarActionsProps {
  currentView: View;
  promptPanelRef: RefObject<PromptPanelHandle | null>;
  mcpPanelRef: RefObject<UnifiedMcpPanelHandle | null>;
  unifiedSkillsPanelRef: RefObject<UnifiedSkillsPanelHandle | null>;
  skillsPageRef: RefObject<SkillsPageHandle | null>;
  skillsDiscoverySource: SkillsPageSource;
  hasUnmanagedSkills: boolean;
  onOpenSkillsDiscovery: () => void;
}

/**
 * 二级视图（提示词 / MCP / 技能 / 技能发现）的顶栏操作按钮（REF-20：自 App.tsx 拆出）。
 * 按钮通过面板暴露的 imperative handle 触发面板内的对话框。
 */
export function ViewToolbarActions({
  currentView,
  promptPanelRef,
  mcpPanelRef,
  unifiedSkillsPanelRef,
  skillsPageRef,
  skillsDiscoverySource,
  hasUnmanagedSkills,
  onOpenSkillsDiscovery,
}: ViewToolbarActionsProps) {
  const { t } = useTranslation();
  switch (currentView) {
    case "prompts":
      return (
        <ToolbarButton
          onClick={() => promptPanelRef.current?.openAdd()}
          icon={<Plus className="w-4 h-4 mr-2" />}
          label={t("prompts.add")}
        />
      );
    case "mcp":
      return (
        <>
          <ToolbarButton
            onClick={() => mcpPanelRef.current?.openImport()}
            icon={<Download className="w-4 h-4 mr-2" />}
            label={t("mcp.importExisting")}
          />
          <ToolbarButton
            onClick={() => mcpPanelRef.current?.openRegistry()}
            icon={<Globe className="w-4 h-4 mr-2" />}
            label={t("mcp.registry.browse")}
          />
          <ToolbarButton
            onClick={() => mcpPanelRef.current?.openSharedSecrets()}
            icon={<KeyRound className="w-4 h-4 mr-2" />}
            label={t("mcp.sharedSecrets.button")}
          />
          <ToolbarButton
            onClick={() => mcpPanelRef.current?.openAdd()}
            icon={<Plus className="w-4 h-4 mr-2" />}
            label={t("mcp.addMcp")}
          />
        </>
      );
    case "skills":
      return (
        <>
          <ToolbarButton
            onClick={() =>
              unifiedSkillsPanelRef.current?.openRestoreFromBackup()
            }
            icon={<History className="w-4 h-4 mr-2" />}
            label={t("skills.restoreFromBackup.button")}
          />
          <ToolbarButton
            onClick={() => unifiedSkillsPanelRef.current?.openInstallFromZip()}
            icon={<FolderArchive className="w-4 h-4 mr-2" />}
            label={t("skills.installFromZip.button")}
          />
          <ToolbarButton
            onClick={() => unifiedSkillsPanelRef.current?.openImport()}
            icon={<Download className="w-4 h-4 mr-2" />}
            label={t("skills.import")}
            className={`relative ${GHOST}`}
            title={
              hasUnmanagedSkills ? t("skills.unmanagedAvailable") : undefined
            }
          >
            {hasUnmanagedSkills && (
              <span
                className="absolute top-1 right-1 h-2 w-2 rounded-full bg-green-500"
                aria-hidden="true"
              />
            )}
          </ToolbarButton>
          <ToolbarButton
            onClick={onOpenSkillsDiscovery}
            icon={<Search className="w-4 h-4 mr-2" />}
            label={t("skills.discover")}
          />
        </>
      );
    case "skillsDiscovery":
      return (
        <>
          {getSkillsPageHeaderActions(skillsDiscoverySource).map(
            ({ key, labelKey, Icon, execute }) => (
              <ToolbarButton
                key={key}
                onClick={() => execute(skillsPageRef.current)}
                icon={<Icon className="w-4 h-4 mr-2" />}
                label={t(labelKey)}
              />
            ),
          )}
        </>
      );
    default:
      return null;
  }
}
