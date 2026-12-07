import { Fragment, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { Check, Copy, Pencil, Trash2, X } from "lucide-react";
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
import type { ProfileSlotSummary } from "@/lib/api/profiles";
import {
  useDeleteProfileMutation,
  useDuplicateProfileMutation,
  useProfileSummariesQuery,
  useProfilesQuery,
  useUpdateProfileMutation,
} from "@/lib/query/profiles";

interface ProfileManageDialogProps {
  isOpen: boolean;
  onClose: () => void;
}

type PendingConfirm = {
  id: string;
  name: string;
};

const APP_LABEL_KEYS: Record<ProfileSlotSummary["app"], string> = {
  claude: "apps.claudeCode",
  "claude-desktop": "apps.claude-desktop",
  codex: "apps.codex",
};

function MissingText({ children }: { children: ReactNode }) {
  return <span className="text-amber-600 dark:text-amber-400">{children}</span>;
}

/** 单个已拍过快照的应用槽位："供应商 · N MCP · N Skills · 提示词"，缺失项标黄 */
function slotSegments(slot: ProfileSlotSummary, t: TFunction): ReactNode[] {
  const segments: ReactNode[] = [];
  if (slot.provider) {
    segments.push(
      slot.provider.name ?? (
        <MissingText>{t("profiles.providerDeleted")}</MissingText>
      ),
    );
  }
  const counted: [number, number, string][] = [
    [slot.mcpCount, slot.mcpMissing, "profiles.summaryMcp"],
    [slot.skillsCount, slot.skillsMissing, "profiles.summarySkills"],
  ];
  for (const [count, missing, key] of counted) {
    if (count + missing === 0) continue;
    segments.push(
      <>
        {t(key, { count })}
        {missing > 0 && (
          <>
            {" "}
            <MissingText>
              {t("profiles.itemsMissing", { count: missing })}
            </MissingText>
          </>
        )}
      </>,
    );
  }
  if (slot.prompt) {
    segments.push(
      slot.prompt.name !== null ? (
        t("profiles.summaryPrompt", { name: slot.prompt.name })
      ) : (
        <MissingText>{t("profiles.promptDeleted")}</MissingText>
      ),
    );
  }
  return segments.length > 0 ? segments : [t("profiles.summaryEmpty")];
}

/** 项目内容摘要：每个已拍过的应用一行，未拍过的应用合并为一行 */
function ProfileSummaryLines({ slots }: { slots: ProfileSlotSummary[] }) {
  const { t } = useTranslation();
  const appLabel = (app: ProfileSlotSummary["app"]) =>
    APP_LABEL_KEYS[app] ? t(APP_LABEL_KEYS[app]) : app;
  const uncaptured = slots.filter((slot) => !slot.captured);

  return (
    <div className="mt-0.5 space-y-0.5 text-xs text-muted-foreground">
      {slots
        .filter((slot) => slot.captured)
        .map((slot) => (
          <div key={slot.app} className="break-words">
            {t("profiles.summaryApp", { app: appLabel(slot.app) })}{" "}
            {slotSegments(slot, t).map((segment, index) => (
              <Fragment key={index}>
                {index > 0 && " · "}
                {segment}
              </Fragment>
            ))}
          </div>
        ))}
      {uncaptured.length > 0 && (
        <div className="break-words">
          {t("profiles.summaryApp", {
            app: uncaptured.map((slot) => appLabel(slot.app)).join(" / "),
          })}{" "}
          <span className="italic">{t("profiles.notCaptured")}</span>
        </div>
      )}
    </div>
  );
}

/**
 * 项目管理对话框（纯快照式）
 *
 * 项目列表全应用共享，重命名/复制/删除作用于共享实体；每个项目下方
 * 展示各应用槽位快照的内容摘要（含已被删除的引用）。快照内容由切换时
 * 的自动保存维护，不提供手动重拍入口。
 */
export function ProfileManageDialog({
  isOpen,
  onClose,
}: ProfileManageDialogProps) {
  const { t } = useTranslation();
  const { data } = useProfilesQuery();
  const { data: summaries } = useProfileSummariesQuery(isOpen);
  const updateMutation = useUpdateProfileMutation();
  const duplicateMutation = useDuplicateProfileMutation();
  const deleteMutation = useDeleteProfileMutation();

  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingName, setEditingName] = useState("");
  const [confirm, setConfirm] = useState<PendingConfirm | null>(null);

  const profiles = data?.profiles ?? [];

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

  const handleDuplicate = (id: string, name: string) => {
    duplicateMutation.mutate(
      { id, name: t("profiles.copyName", { name }) },
      { onSuccess: (created) => startRename(created.id, created.name) },
    );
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
                      autoFocus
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
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-sm">{profile.name}</div>
                      {summaries?.[profile.id] && (
                        <ProfileSummaryLines slots={summaries[profile.id]} />
                      )}
                    </div>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7 shrink-0"
                      title={t("profiles.rename")}
                      onClick={() => startRename(profile.id, profile.name)}
                    >
                      <Pencil className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7 shrink-0"
                      title={t("profiles.duplicate")}
                      onClick={() => handleDuplicate(profile.id, profile.name)}
                      disabled={duplicateMutation.isPending}
                    >
                      <Copy className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7 shrink-0"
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
