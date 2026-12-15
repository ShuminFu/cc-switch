import React from "react";
import { useTranslation } from "react-i18next";
import { FolderOpen } from "lucide-react";
import { toast } from "sonner";
import { workspaceApi } from "@/lib/api/workspace";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";

type WorkspaceSubdir = "workspace" | "memory";

interface WorkspaceDirectoryButtonProps {
  subdir: WorkspaceSubdir;
  /** The resolved directory to show; the label is shown until it is known. */
  path?: string | null;
  className?: string;
}

/**
 * Shows the resolved workspace (or daily-memory) folder and opens it in the
 * file manager.
 */
const WorkspaceDirectoryButton: React.FC<WorkspaceDirectoryButtonProps> = ({
  subdir,
  path,
  className,
}) => {
  const { t } = useTranslation();

  const handleOpen = async () => {
    try {
      await workspaceApi.openDirectory(subdir);
    } catch (error) {
      toast.error(t("workspace.openDirectoryFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    }
  };

  return (
    <button
      type="button"
      onClick={() => void handleOpen()}
      title={t("workspace.openDirectory")}
      className={cn(
        "text-sm text-muted-foreground hover:text-foreground transition-colors inline-flex items-center gap-1 min-w-0 max-w-full rounded-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
        className,
      )}
    >
      <span className="truncate">{path || t("workspace.openDirectory")}</span>
      <FolderOpen className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
    </button>
  );
};

export default WorkspaceDirectoryButton;
