import React, { useState, useEffect, useCallback, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import MarkdownEditor from "@/components/MarkdownEditor";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { workspaceApi } from "@/lib/api/workspace";
import { useDarkMode } from "@/hooks/useDarkMode";
import { extractErrorMessage } from "@/utils/errorUtils";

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
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  // Set when the current file could not be read; saving is blocked so the
  // buffer (empty or left over from another file) never overwrites it.
  const [loadError, setLoadError] = useState<string | null>(null);
  // Only the latest read may populate the editor (guards against A/B races).
  const requestIdRef = useRef(0);
  const isDarkMode = useDarkMode();

  useEffect(() => {
    if (!isOpen || !filename) return;

    const requestId = ++requestIdRef.current;
    const isLatest = () => requestId === requestIdRef.current;
    setContent("");
    setLoadError(null);
    setLoading(true);
    workspaceApi
      .readFile(filename)
      .then((data) => {
        if (!isLatest()) return;
        setContent(data ?? "");
      })
      .catch((err) => {
        if (!isLatest()) return;
        console.error("Failed to read workspace file:", err);
        setLoadError(extractErrorMessage(err));
        toast.error(t("workspace.loadFailed"));
      })
      .finally(() => {
        if (isLatest()) setLoading(false);
      });
  }, [isOpen, filename, t]);

  const handleSave = useCallback(async () => {
    if (loadError !== null) return;
    setSaving(true);
    try {
      await workspaceApi.writeFile(filename, content);
      toast.success(t("workspace.saveSuccess"));
    } catch (err) {
      console.error("Failed to save workspace file:", err);
      toast.error(t("workspace.saveFailed"));
    } finally {
      setSaving(false);
    }
  }, [filename, content, loadError, t]);

  return (
    <FullScreenPanel
      isOpen={isOpen}
      title={t("workspace.editing", { filename })}
      onClose={onClose}
      footer={
        <Button
          onClick={handleSave}
          disabled={saving || loading || loadError !== null}
        >
          {saving ? t("common.saving") : t("common.save")}
        </Button>
      }
    >
      {loading ? (
        <div className="flex items-center justify-center h-64 text-muted-foreground">
          {t("prompts.loading")}
        </div>
      ) : loadError !== null ? (
        <div
          role="alert"
          className="flex flex-col items-center justify-center gap-2 h-64 text-center"
        >
          <p className="text-sm font-medium text-destructive">
            {t("workspace.loadFailed")}
          </p>
          {loadError && (
            <p className="max-w-full break-words text-xs text-muted-foreground">
              {loadError}
            </p>
          )}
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
    </FullScreenPanel>
  );
};

export default WorkspaceFileEditor;
