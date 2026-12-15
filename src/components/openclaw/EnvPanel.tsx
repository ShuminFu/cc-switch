import { useDarkMode } from "@/hooks/useDarkMode";
import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Save } from "lucide-react";
import { toast } from "sonner";
import { useOpenClawEnv, useSaveOpenClawEnv } from "@/hooks/useOpenClaw";
import { useConfirmDiscard } from "@/hooks/useDiscardChangesGuard";
import { extractErrorMessage } from "@/utils/errorUtils";
import { Button } from "@/components/ui/button";
import JsonEditor from "@/components/JsonEditor";
import { parseOpenClawEnvEditorValue } from "./utils";

const EnvPanel: React.FC = () => {
  const { t } = useTranslation();
  const { data: envData, isLoading } = useOpenClawEnv();
  const saveEnvMutation = useSaveOpenClawEnv();
  const isDarkMode = useDarkMode();
  const savedValue = useMemo(
    () =>
      envData && Object.keys(envData).length > 0
        ? JSON.stringify(envData, null, 2)
        : "{}",
    [envData],
  );
  // Unsaved edits; undefined while the editor shows the file. A refetch
  // updates the file's text but never replaces a draft.
  const [draft, setDraft] = useState<string | undefined>(undefined);
  const editorValue = draft ?? savedValue;
  const isDirty = draft !== undefined && draft !== savedValue;
  const { confirmDialog } = useConfirmDiscard(isDirty, {
    guardNavigation: true,
  });

  const handleSave = async () => {
    const submitted = editorValue;
    try {
      const env = parseOpenClawEnvEditorValue(submitted);
      await saveEnvMutation.mutateAsync(env);
      // Follow the file again, unless the user kept typing during the save.
      setDraft((current) => (current === submitted ? undefined : current));
      toast.success(t("openclaw.env.saveSuccess"));
    } catch (error) {
      const detail = extractErrorMessage(error);
      let description = detail || undefined;
      if (detail === "OPENCLAW_ENV_EMPTY") {
        description = t("openclaw.env.empty", {
          defaultValue:
            "OpenClaw env cannot be empty. Use {} for an empty object.",
        });
      } else if (detail === "OPENCLAW_ENV_INVALID_JSON") {
        description = t("openclaw.env.invalidJson", {
          defaultValue: "OpenClaw env must be valid JSON.",
        });
      } else if (detail === "OPENCLAW_ENV_OBJECT_REQUIRED") {
        description = t("openclaw.env.objectRequired", {
          defaultValue: "OpenClaw env must be a JSON object.",
        });
      }
      toast.error(t("openclaw.env.saveFailed"), {
        description,
      });
    }
  };

  if (isLoading) {
    return (
      <div className="px-6 pt-4 pb-8 flex items-center justify-center min-h-[200px]">
        <div className="text-sm text-muted-foreground">
          {t("common.loading")}
        </div>
      </div>
    );
  }

  return (
    <div className="px-6 pt-4 pb-8">
      <p className="text-sm text-muted-foreground mb-4">
        {t("openclaw.env.description")}
      </p>
      <p className="text-xs text-muted-foreground mb-4">
        {t("openclaw.env.editorHint", {
          defaultValue:
            "Edit the full env section as JSON. Nested objects such as env.vars and env.shellEnv are supported.",
        })}
      </p>

      <JsonEditor
        value={editorValue}
        // Text edited back to what the file holds is not a draft, so the
        // editor follows the file again.
        onChange={(value) => setDraft(value === savedValue ? undefined : value)}
        darkMode={isDarkMode}
        rows={18}
        showValidation={true}
        language="json"
      />

      <div className="flex justify-end mt-4">
        <Button
          size="sm"
          onClick={handleSave}
          disabled={saveEnvMutation.isPending}
        >
          <Save className="w-4 h-4 mr-1" />
          {saveEnvMutation.isPending ? t("common.saving") : t("common.save")}
        </Button>
      </div>
      {confirmDialog}
    </div>
  );
};

export default EnvPanel;
