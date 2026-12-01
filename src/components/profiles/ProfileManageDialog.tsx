import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Check,
  CloudDownload,
  CloudUpload,
  Download,
  Link,
  Pencil,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { copyText } from "@/lib/clipboard";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { profilesApi } from "@/lib/api/profiles";
import { settingsApi } from "@/lib/api";
import { extractErrorMessage } from "@/utils/errorUtils";
import { focusOnMount } from "@/utils/domUtils";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import {
  useDeleteProfileMutation,
  useProfilesQuery,
  useUpdateProfileMutation,
} from "@/lib/query/profiles";
import { queryKeys } from "@/lib/query/keys";
import type { ProfileBundleImportResult } from "@/lib/api/profiles";
import { BundleKeyPromptDialog } from "./BundleKeyPromptDialog";
import { SharedProjectsDialog } from "./SharedProjectsDialog";

interface ProfileManageDialogProps {
  isOpen: boolean;
  onClose: () => void;
}

type PendingConfirm = {
  id: string;
  name: string;
};

/**
 * 项目管理对话框（纯快照式）
 *
 * 项目列表全应用共享，重命名/删除作用于共享实体。
 * 快照内容由切换时的自动保存维护，不提供手动重拍入口。
 */
export function ProfileManageDialog({
  isOpen,
  onClose,
}: ProfileManageDialogProps) {
  const { t } = useTranslation();
  const { data } = useProfilesQuery();
  const updateMutation = useUpdateProfileMutation();
  const deleteMutation = useDeleteProfileMutation();

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingName, setEditingName] = useState("");
  const [confirm, setConfirm] = useState<PendingConfirm | null>(null);
  // 导入后需要补填密钥的供应商（FEAT-07）
  const [missingSecrets, setMissingSecrets] = useState<
    ProfileBundleImportResult["missingSecrets"]
  >([]);
  const [sharedOpen, setSharedOpen] = useState(false);

  const profiles = data?.profiles ?? [];
  const queryClient = useQueryClient();
  const bundleFilter = { name: "CC Switch Profile", extensions: ["json"] };

  // 分享链接（FEAT-07）：同样去掉所有密钥；太大时提示改用分享包文件
  const copyShareLink = async (id: string) => {
    try {
      await copyText(await profilesApi.shareLink(id));
      toast.success(t("profiles.bundle.linkCopied"));
    } catch (error) {
      toast.error(t("profiles.bundle.linkFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    }
  };

  // 分享包导出 / 导入（FEAT-07）：导出会去掉所有密钥
  const exportBundle = async (id: string, name: string) => {
    try {
      const safeName = `${name.replace(/[^\w.-]+/g, "_") || "profile"}.ccswitch-profile.json`;
      const filePath = await settingsApi.saveFileDialog(safeName, bundleFilter);
      if (!filePath) return;
      await profilesApi.exportBundle(id, filePath);
      toast.success(t("profiles.bundle.exported", { path: filePath }));
    } catch (error) {
      toast.error(t("profiles.bundle.exportFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    }
  };

  // 发布到同步存储的共享目录（FEAT-07）：同样去掉所有密钥，不加密
  const publishShared = async (id: string) => {
    try {
      const result = await profilesApi.publishShared(id);
      toast.success(
        t("profiles.shared.published", { path: result.remotePath }),
      );
    } catch (error) {
      toast.error(t("profiles.shared.publishFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    }
  };

  const importBundle = async () => {
    try {
      const filePath = await settingsApi.openFileDialog(bundleFilter);
      if (!filePath) return;
      await handleImported(await profilesApi.importBundle(filePath));
    } catch (error) {
      toast.error(t("profiles.bundle.importFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
    }
  };

  // 分享包 / 同步存储导入后的共同处理：刷新列表、打开补填密钥对话框
  const handleImported = async (result: ProfileBundleImportResult) => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.profiles });
    await queryClient.invalidateQueries({ queryKey: queryKeys.providersAll });
    const notes: string[] = [];
    if (result.missingSecrets.length > 0) {
      setMissingSecrets(result.missingSecrets);
    }
    if (result.skillsToInstall.length > 0) {
      notes.push(
        t("profiles.bundle.skillsToInstall", {
          names: result.skillsToInstall.map((s) => s.name).join(", "),
        }),
      );
    }
    toast.success(
      t("profiles.bundle.imported", {
        name: result.profileName,
        providers: result.providersAdded,
        mcp: result.mcpAdded,
      }),
      {
        description: notes.join("\n") || undefined,
        duration: notes.length > 0 ? 12000 : undefined,
        closeButton: true,
      },
    );
  };

  const startRename = (id: string, name: string) => {
    setEditingId(id);
    setEditingName(name);
  };

  const cancelRename = () => {
    setEditingId(null);
    setEditingName("");
  };

  const saveRename = () => {
    const name = editingName.trim();
    if (!name || !editingId) return;
    updateMutation.mutate({ id: editingId, name }, { onSuccess: cancelRename });
  };

  const handleConfirm = () => {
    if (!confirm) return;
    deleteMutation.mutate(confirm.id);
    setConfirm(null);
  };

  return (
    <>
      <Dialog
        open={isOpen}
        onOpenChange={(open) => {
          if (!open) {
            cancelRename();
            onClose();
          }
        }}
      >
        <DialogContent className="max-w-md">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle>{t("profiles.manageTitle")}</DialogTitle>
            <DialogDescription>
              {t("profiles.manageDescription")}
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-[50vh] space-y-1 overflow-y-auto px-6 pb-4 pt-3">
            {profiles.length === 0 && (
              <div className="py-4 text-center text-sm text-muted-foreground">
                {t("profiles.empty")}
              </div>
            )}
            {profiles.map((profile) => (
              <div
                key={profile.id}
                className="flex items-center gap-1.5 rounded-md px-2 py-1.5 hover:bg-muted/50"
              >
                {editingId === profile.id ? (
                  <>
                    <Input
                      value={editingName}
                      onChange={(e) => setEditingName(e.target.value)}
                      className="h-7 flex-1"
                      ref={focusOnMount}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") saveRename();
                        if (e.key === "Escape") cancelRename();
                      }}
                    />
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("common.confirm")}
                      onClick={saveRename}
                      disabled={!editingName.trim() || updateMutation.isPending}
                    >
                      <Check className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("common.cancel")}
                      onClick={cancelRename}
                    >
                      <X className="h-3.5 w-3.5" />
                    </Button>
                  </>
                ) : (
                  <>
                    <span className="flex-1 truncate text-sm">
                      {profile.name}
                    </span>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("profiles.bundle.export")}
                      aria-label={t("profiles.bundle.export")}
                      onClick={() =>
                        void exportBundle(profile.id, profile.name)
                      }
                    >
                      <Download className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("profiles.bundle.copyLink")}
                      aria-label={t("profiles.bundle.copyLink")}
                      onClick={() => void copyShareLink(profile.id)}
                    >
                      <Link className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("profiles.shared.publish")}
                      aria-label={t("profiles.shared.publishNamed", {
                        name: profile.name,
                      })}
                      onClick={() => void publishShared(profile.id)}
                    >
                      <CloudUpload className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("profiles.rename")}
                      onClick={() => startRename(profile.id, profile.name)}
                    >
                      <Pencil className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7"
                      title={t("profiles.delete")}
                      onClick={() =>
                        setConfirm({
                          id: profile.id,
                          name: profile.name,
                        })
                      }
                    >
                      <Trash2 className="h-3.5 w-3.5 text-destructive" />
                    </Button>
                  </>
                )}
              </div>
            ))}
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="ghost"
              className="mr-auto gap-1.5"
              onClick={() => void importBundle()}
            >
              <Upload className="h-3.5 w-3.5" />
              {t("profiles.bundle.import")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              className="gap-1.5"
              onClick={() => setSharedOpen(true)}
            >
              <CloudDownload className="h-3.5 w-3.5" />
              {t("profiles.shared.import")}
            </Button>
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                cancelRename();
                onClose();
              }}
            >
              {t("common.close")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <SharedProjectsDialog
        open={sharedOpen}
        onClose={() => setSharedOpen(false)}
        onImported={handleImported}
      />
      <BundleKeyPromptDialog
        missing={missingSecrets}
        open={missingSecrets.length > 0}
        onClose={() => setMissingSecrets([])}
      />

      {confirm && (
        <ConfirmDialog
          isOpen
          title={t("profiles.deleteConfirmTitle")}
          message={t("profiles.deleteConfirmMessage", { name: confirm.name })}
          variant="destructive"
          onConfirm={handleConfirm}
          onCancel={() => setConfirm(null)}
        />
      )}
    </>
  );
}
