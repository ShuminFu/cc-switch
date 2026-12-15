import { useDarkMode } from "@/hooks/useDarkMode";
import React, { useState, useEffect, useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import MarkdownEditor from "@/components/MarkdownEditor";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { useConfirmDiscard } from "@/hooks/useDiscardChangesGuard";
import { workspaceApi } from "@/lib/api/workspace";

interface WorkspaceFileEditorProps {
  filename: string;
  isOpen: boolean;
  onClose: () => void;
}

const WorkspaceFileEditor: React.FC<WorkspaceFileEditorProps> = ({
  filename,
  isOpen,
  onClose,
}) => {
  const { t } = useTranslation();
  const [content, setContent] = useState("");
  // The text last read from or written to disk; edits that differ are unsaved.
  const [savedContent, setSavedContent] = useState("");
  const [loading, setLoading] = useState(true);
  // True when the last read of `filename` failed. Save stays disabled until a
  // read succeeds, so an empty buffer can never overwrite the file on disk.
  const [loadFailed, setLoadFailed] = useState(false);
  const [reloadToken, setReloadToken] = useState(0);
  const [saving, setSaving] = useState(false);
  const isDarkMode = useDarkMode();

  useEffect(() => {
    if (!isOpen || !filename) return;

    // Start every open from an empty buffer and drop responses for a file
    // that is no longer open, so one file's text never lands in another.
    let cancelled = false;
    setContent("");
    setSavedContent("");
    setLoadFailed(false);
    setLoading(true);
    workspaceApi
      .readFile(filename)
      .then((data) => {
        if (cancelled) return;
        setContent(data ?? "");
        setSavedContent(data ?? "");
      })
      .catch((err) => {
        if (cancelled) return;
        console.error("Failed to read workspace file:", err);
        setLoadFailed(true);
        toast.error(t("workspace.loadFailed"));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [isOpen, filename, reloadToken, t]);

  const handleSave = useCallback(async () => {
    if (loading || loadFailed) return;
    setSaving(true);
    try {
      await workspaceApi.writeFile(filename, content);
      setSavedContent(content);
      toast.success(t("workspace.saveSuccess"));
    } catch (err) {
      console.error("Failed to save workspace file:", err);
      toast.error(t("workspace.saveFailed"));
    } finally {
      setSaving(false);
    }
  }, [filename, content, loading, loadFailed, t]);

  const isDirty = !loading && !loadFailed && content !== savedContent;
  const { confirmDiscard, confirmDialog } = useConfirmDiscard(isDirty);

  return (
    <FullScreenPanel
      isOpen={isOpen}
      title={t("workspace.editing", { filename })}
      onClose={() => confirmDiscard(onClose)}
      footer={
        <Button onClick={handleSave} disabled={saving || loading || loadFailed}>
          {saving ? t("common.saving") : t("common.save")}
        </Button>
      }
    >
      {loading ? (
        <div className="flex items-center justify-center h-64 text-muted-foreground">
          {t("prompts.loading")}
        </div>
      ) : loadFailed ? (
        <div
          role="alert"
          className="flex flex-col items-center justify-center gap-3 h-64 text-sm text-muted-foreground"
        >
          <p>{t("workspace.loadFailedHint", { filename })}</p>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setReloadToken((n) => n + 1)}
          >
            {t("common.retry")}
          </Button>
        </div>
      ) : (
        <MarkdownEditor
          value={content}
          onChange={setContent}
          darkMode={isDarkMode}
          placeholder={`# ${filename}\n\n...`}
          minHeight="calc(100vh - 240px)"
        />
      )}
      {confirmDialog}
    </FullScreenPanel>
  );
};

export default WorkspaceFileEditor;
