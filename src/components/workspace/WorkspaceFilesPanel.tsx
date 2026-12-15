import React, { useState, useEffect, useCallback, useRef } from "react";
import { useTranslation } from "react-i18next";
import {
  FileCode,
  Heart,
  User,
  IdCard,
  Wrench,
  Brain,
  Activity,
  Rocket,
  Power,
  CheckCircle2,
  Circle,
  AlertTriangle,
  Calendar,
  ChevronRight,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { workspaceApi, type WorkspaceFileStatus } from "@/lib/api/workspace";
import { extractErrorMessage } from "@/utils/errorUtils";
import { useOpenClawWorkspaceDirs } from "@/hooks/useOpenClawWorkspaceDirs";
import WorkspaceFileEditor from "./WorkspaceFileEditor";
import DailyMemoryPanel from "./DailyMemoryPanel";
import WorkspaceDirectoryButton from "./WorkspaceDirectoryButton";

interface WorkspaceFile {
  filename: string;
  icon: LucideIcon;
  descKey: string;
}

const WORKSPACE_FILES: WorkspaceFile[] = [
  { filename: "AGENTS.md", icon: FileCode, descKey: "workspace.files.agents" },
  { filename: "SOUL.md", icon: Heart, descKey: "workspace.files.soul" },
  { filename: "USER.md", icon: User, descKey: "workspace.files.user" },
  {
    filename: "IDENTITY.md",
    icon: IdCard,
    descKey: "workspace.files.identity",
  },
  { filename: "TOOLS.md", icon: Wrench, descKey: "workspace.files.tools" },
  { filename: "MEMORY.md", icon: Brain, descKey: "workspace.files.memory" },
  {
    filename: "HEARTBEAT.md",
    icon: Activity,
    descKey: "workspace.files.heartbeat",
  },
  {
    filename: "BOOTSTRAP.md",
    icon: Rocket,
    descKey: "workspace.files.bootstrap",
  },
  { filename: "BOOT.md", icon: Power, descKey: "workspace.files.boot" },
];

const WorkspaceFilesPanel: React.FC = () => {
  const { t } = useTranslation();
  const [editingFile, setEditingFile] = useState<string | null>(null);
  // Bumped on every open so each file gets a fresh editor instance and no
  // text or load state carries over from the previously opened file.
  const [editorKey, setEditorKey] = useState(0);
  const [fileStatus, setFileStatus] = useState<
    Record<string, WorkspaceFileStatus>
  >({});
  // Latest status request per file, so a slow answer never replaces a newer one.
  const latestRequest = useRef<Record<string, number>>({});
  const requestCount = useRef(0);
  const [showDailyMemory, setShowDailyMemory] = useState(false);
  const workspaceDirs = useOpenClawWorkspaceDirs();

  // Metadata only (CCS-291): no file content goes over IPC for the dots.
  const refreshStatus = useCallback(async (filenames: string[]) => {
    const request = ++requestCount.current;
    for (const filename of filenames) {
      latestRequest.current[filename] = request;
    }
    let statuses: WorkspaceFileStatus[];
    try {
      statuses = await workspaceApi.getFileStatus(filenames);
    } catch (err) {
      console.error("Failed to check workspace files:", err);
      const error = extractErrorMessage(err) || String(err);
      statuses = filenames.map((filename) => ({
        filename,
        exists: false,
        sizeBytes: null,
        modifiedAt: null,
        error,
      }));
    }
    setFileStatus((prev) => {
      const next = { ...prev };
      for (const status of statuses) {
        if (latestRequest.current[status.filename] === request) {
          next[status.filename] = status;
        }
      }
      return next;
    });
  }, []);

  useEffect(() => {
    void refreshStatus(WORKSPACE_FILES.map((f) => f.filename));
  }, [refreshStatus]);

  const openEditor = (filename: string) => {
    setEditorKey((key) => key + 1);
    setEditingFile(filename);
  };

  const handleEditorClose = () => {
    const closedFile = editingFile;
    setEditingFile(null);
    // Only the edited file can have changed (it may have been created).
    if (closedFile) void refreshStatus([closedFile]);
  };

  return (
    <div className="px-6 pt-4 pb-8">
      <WorkspaceDirectoryButton
        subdir="workspace"
        path={workspaceDirs?.workspace}
        className="mb-6"
      />

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        {WORKSPACE_FILES.map((file) => {
          const Icon = file.icon;
          const status = fileStatus[file.filename];
          // A read error is shown apart from "missing" (CCS-291).
          const statusLabel = !status
            ? undefined
            : status.error
              ? t("workspace.fileStatus.unreadable", { error: status.error })
              : status.exists
                ? t("workspace.fileStatus.exists")
                : t("workspace.fileStatus.missing");

          return (
            <button
              key={file.filename}
              onClick={() => openEditor(file.filename)}
              className="flex items-start gap-3 p-4 rounded-xl border border-border bg-card hover:bg-accent/50 transition-colors text-left group"
            >
              <div className="mt-0.5 text-muted-foreground group-hover:text-foreground transition-colors">
                <Icon className="w-5 h-5" />
              </div>
              <div className="flex-1 min-w-0">
                <div className="flex items-center gap-2">
                  <span className="font-medium text-sm text-foreground">
                    {file.filename}
                  </span>
                  <span
                    role={statusLabel ? "img" : undefined}
                    aria-label={statusLabel}
                    title={statusLabel}
                    className="inline-flex flex-shrink-0"
                  >
                    {status?.error ? (
                      <AlertTriangle className="w-3.5 h-3.5 text-amber-500" />
                    ) : status?.exists ? (
                      <CheckCircle2 className="w-3.5 h-3.5 text-emerald-500" />
                    ) : (
                      <Circle className="w-3.5 h-3.5 text-muted-foreground/40" />
                    )}
                  </span>
                </div>
                <p className="text-xs text-muted-foreground mt-0.5">
                  {t(file.descKey)}
                </p>
              </div>
            </button>
          );
        })}

        {/* Daily Memory — inline with workspace files */}
        <button
          onClick={() => setShowDailyMemory(true)}
          className="flex items-start gap-3 p-4 rounded-xl border border-border bg-card hover:bg-accent/50 transition-colors text-left group"
        >
          <div className="mt-0.5 text-muted-foreground group-hover:text-foreground transition-colors">
            <Calendar className="w-5 h-5" />
          </div>
          <div className="flex-1 min-w-0">
            <span className="font-medium text-sm text-foreground">
              {t("workspace.dailyMemory.cardTitle")}
            </span>
            <p className="text-xs text-muted-foreground mt-0.5">
              {t("workspace.dailyMemory.cardDescription")}
            </p>
          </div>
          <div className="mt-0.5 text-muted-foreground group-hover:text-foreground transition-colors">
            <ChevronRight className="w-4 h-4" />
          </div>
        </button>
      </div>

      <WorkspaceFileEditor
        key={editorKey}
        filename={editingFile ?? ""}
        isOpen={!!editingFile}
        onClose={handleEditorClose}
      />

      <DailyMemoryPanel
        isOpen={showDailyMemory}
        onClose={() => setShowDailyMemory(false)}
      />
    </div>
  );
};

export default WorkspaceFilesPanel;
