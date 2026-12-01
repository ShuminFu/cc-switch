import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, Loader2, RefreshCw, Trash2 } from "lucide-react";
import { toast } from "sonner";
import {
  profilesApi,
  type ProfileBundleImportResult,
  type SharedProject,
} from "@/lib/api/profiles";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";

interface SharedProjectsDialogProps {
  open: boolean;
  onClose: () => void;
  /** 导入成功后交给调用方（刷新列表、打开补填密钥对话框） */
  onImported: (result: ProfileBundleImportResult) => void | Promise<void>;
}

const formatSize = (size: number | null) => {
  if (size == null) return null;
  return size < 1024 ? `${size} B` : `${(size / 1024).toFixed(1)} KB`;
};

/**
 * 同步存储共享目录里的项目（FEAT-07）
 *
 * 列表来自已启用的 WebDAV / S3 同步存储的 `shared-projects/` 目录，
 * 导入规则与分享包相同：只新增缺失条目、MCP 默认关闭、不改 live 配置。
 */
export function SharedProjectsDialog({
  open,
  onClose,
  onImported,
}: SharedProjectsDialogProps) {
  const { t } = useTranslation();
  const [projects, setProjects] = useState<SharedProject[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState<SharedProject | null>(
    null,
  );

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setProjects(await profilesApi.listShared());
    } catch (err) {
      setProjects([]);
      setError(extractErrorMessage(err) || t("profiles.shared.listFailed"));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    if (open) void load();
  }, [open, load]);

  const importProject = async (project: SharedProject) => {
    setBusy(project.fileName);
    try {
      const result = await profilesApi.importShared(project.fileName);
      onClose();
      await onImported(result);
    } catch (err) {
      toast.error(t("profiles.bundle.importFailed"), {
        description: extractErrorMessage(err) || undefined,
      });
    } finally {
      setBusy(null);
    }
  };

  const removeProject = async (project: SharedProject) => {
    setConfirmRemove(null);
    setBusy(project.fileName);
    try {
      await profilesApi.unpublishShared(project.fileName);
      toast.success(t("profiles.shared.removed", { name: project.name }));
      await load();
    } catch (err) {
      toast.error(t("profiles.shared.removeFailed"), {
        description: extractErrorMessage(err) || undefined,
      });
    } finally {
      setBusy(null);
    }
  };

  return (
    <>
      <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
        <DialogContent className="max-w-md">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle>{t("profiles.shared.title")}</DialogTitle>
            <DialogDescription>
              {t("profiles.shared.description")}
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-[50vh] space-y-1 overflow-y-auto px-6 pb-4 pt-3">
            {loading && (
              <div className="flex items-center justify-center gap-2 py-4 text-sm text-muted-foreground">
                <Loader2 className="h-4 w-4 animate-spin" />
                {t("profiles.shared.loading")}
              </div>
            )}
            {!loading && error && (
              <div
                role="alert"
                className="py-4 text-center text-sm text-destructive"
              >
                {error}
              </div>
            )}
            {!loading && !error && projects.length === 0 && (
              <div className="py-4 text-center text-sm text-muted-foreground">
                {t("profiles.shared.empty")}
              </div>
            )}
            {!loading &&
              !error &&
              projects.map((project) => {
                const meta = [
                  formatSize(project.size),
                  project.modifiedAt != null
                    ? new Date(project.modifiedAt * 1000).toLocaleString()
                    : null,
                ]
                  .filter(Boolean)
                  .join(" · ");
                return (
                  <div
                    key={project.fileName}
                    className="flex items-center gap-1.5 rounded-md px-2 py-1.5 hover:bg-muted/50"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-sm">{project.name}</div>
                      {meta && (
                        <div className="truncate text-xs text-muted-foreground">
                          {meta}
                        </div>
                      )}
                    </div>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("profiles.shared.importOne")}
                      aria-label={t("profiles.shared.importOneNamed", {
                        name: project.name,
                      })}
                      disabled={busy !== null}
                      onClick={() => void importProject(project)}
                    >
                      {busy === project.fileName ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Download className="h-3.5 w-3.5" />
                      )}
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("profiles.shared.remove")}
                      aria-label={t("profiles.shared.removeNamed", {
                        name: project.name,
                      })}
                      disabled={busy !== null}
                      onClick={() => setConfirmRemove(project)}
                    >
                      <Trash2 className="h-3.5 w-3.5 text-destructive" />
                    </Button>
                  </div>
                );
              })}
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="ghost"
              className="mr-auto gap-1.5"
              disabled={loading}
              onClick={() => void load()}
            >
              <RefreshCw className="h-3.5 w-3.5" />
              {t("profiles.shared.refresh")}
            </Button>
            <Button type="button" variant="outline" onClick={onClose}>
              {t("common.close")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      {confirmRemove && (
        <ConfirmDialog
          isOpen
          title={t("profiles.shared.removeConfirmTitle")}
          message={t("profiles.shared.removeConfirmMessage", {
            name: confirmRemove.name,
          })}
          variant="destructive"
          onConfirm={() => void removeProject(confirmRemove)}
          onCancel={() => setConfirmRemove(null)}
        />
      )}
    </>
  );
}
