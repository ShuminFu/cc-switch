import React, { useState, useEffect, useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import MarkdownEditor from "@/components/MarkdownEditor";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { workspaceApi } from "@/lib/api/workspace";
import { useDarkMode } from "@/hooks/useDarkMode";
import { isTextDirty } from "@/utils/textNormalization";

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
  // 最近一次从磁盘读取或成功保存的内容，用于判断是否有未保存修改
  const [savedContent, setSavedContent] = useState("");
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const isDarkMode = useDarkMode();

  useEffect(() => {
    if (!isOpen || !filename) return;

    // 组件在切换文件时保持挂载：每个文件都从空快照开始，读取失败时也不会误报未保存
    let cancelled = false;
    setContent("");
    setSavedContent("");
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
        toast.error(t("workspace.loadFailed"));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [isOpen, filename, t]);

  const isDirty = !loading && isTextDirty(content, savedContent);

  const handleSave = useCallback(async () => {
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
  }, [filename, content, t]);

  return (
    <FullScreenPanel
      isOpen={isOpen}
      title={t("workspace.editing", { filename })}
      onClose={onClose}
      isDirty={isDirty}
      onSave={handleSave}
      saveDisabled={saving || loading}
      footer={
        <Button onClick={handleSave} disabled={saving || loading}>
          {saving ? t("common.saving") : t("common.save")}
        </Button>
      }
    >
      {loading ? (
        <div className="flex items-center justify-center h-64 text-muted-foreground">
          {t("prompts.loading")}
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
