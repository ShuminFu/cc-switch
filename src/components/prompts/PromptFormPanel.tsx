import React, { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Checkbox } from "@/components/ui/checkbox";
import MarkdownEditor from "@/components/MarkdownEditor";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { DEFAULT_EXAMPLE, PLACEHOLDER_EXAMPLE } from "./PromptVariablesDialog";
import type { Prompt, AppId } from "@/lib/api";
import {
  declarativeAppsApi,
  declarativeAppsKey,
} from "@/lib/api/declarativeApps";

/** Apps with a prompt file a prompt can also be written to (AG-14). */
const SHAREABLE_APPS: readonly string[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

interface PromptFormPanelProps {
  appId: AppId;
  editingId?: string;
  initialData?: Prompt;
  onSave: (id: string, prompt: Prompt) => Promise<void>;
  onClose: () => void;
}

const PromptFormPanel: React.FC<PromptFormPanelProps> = ({
  appId,
  editingId,
  initialData,
  onSave,
  onClose,
}) => {
  const { t } = useTranslation();
  const appName = t(`apps.${appId}`);
  const filenameMap: Record<AppId, string> = {
    claude: "CLAUDE.md",
    "claude-desktop": "CLAUDE.md",
    codex: "AGENTS.md",
    gemini: "GEMINI.md",
    grokbuild: "AGENTS.md",
    opencode: "AGENTS.md",
    openclaw: "AGENTS.md",
    hermes: "AGENTS.md",
  };
  const filename = filenameMap[appId];
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [content, setContent] = useState("");
  const [targetApps, setTargetApps] = useState<string[]>([]);
  const [templated, setTemplated] = useState(false);
  // AG-14: the prompt belongs to `ownerApp` when it is shared from there.
  const ownerApp = initialData?.ownerApp ?? appId;
  const shareable = SHAREABLE_APPS.filter((a) => a !== ownerApp);
  // CA-21: declarative apps that declare a prompt file.
  const { data: declarativeApps } = useQuery({
    queryKey: declarativeAppsKey,
    queryFn: () => declarativeAppsApi.list(),
  });
  const declarativeTargets = (declarativeApps ?? [])
    .filter((a) => a.spec.promptFile)
    .map((a) => ({ id: a.spec.id, name: a.spec.name }));
  const [saving, setSaving] = useState(false);
  const [isDarkMode, setIsDarkMode] = useState(false);

  useEffect(() => {
    setIsDarkMode(document.documentElement.classList.contains("dark"));

    const observer = new MutationObserver(() => {
      setIsDarkMode(document.documentElement.classList.contains("dark"));
    });

    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["class"],
    });

    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (initialData) {
      setName(initialData.name);
      setDescription(initialData.description || "");
      setContent(initialData.content);
      setTargetApps(initialData.targetApps ?? []);
      setTemplated(initialData.templated === true);
    }
  }, [initialData]);

  const handleSave = async () => {
    if (!name.trim()) {
      return;
    }

    setSaving(true);
    try {
      const id = editingId || `prompt-${Date.now()}`;
      const timestamp = Math.floor(Date.now() / 1000);
      const prompt: Prompt = {
        id,
        name: name.trim(),
        description: description.trim() || undefined,
        content: content.trim(),
        enabled: initialData?.enabled || false,
        createdAt: initialData?.createdAt || timestamp,
        updatedAt: timestamp,
        sortIndex: initialData?.sortIndex,
        targetApps: (() => {
          // Drop targets whose plugin is gone (they can no longer be written).
          const kept = declarativeApps
            ? targetApps.filter(
                (a) =>
                  SHAREABLE_APPS.includes(a) ||
                  declarativeTargets.some((d) => d.id === a),
              )
            : targetApps;
          return kept.length > 0 ? kept : undefined;
        })(),
        templated,
        ownerApp: initialData?.ownerApp,
      };
      await onSave(id, prompt);
      onClose();
    } catch (error) {
      // Error handled by hook
    } finally {
      setSaving(false);
    }
  };

  const title = editingId
    ? t("prompts.editTitle", { appName })
    : t("prompts.addTitle", { appName });

  return (
    <FullScreenPanel
      isOpen={true}
      title={title}
      onClose={onClose}
      footer={
        <Button
          type="button"
          onClick={handleSave}
          disabled={!name.trim() || saving}
          className="bg-primary text-primary-foreground hover:bg-primary/90 disabled:opacity-50 disabled:cursor-not-allowed"
        >
          {saving ? t("common.saving") : t("common.save")}
        </Button>
      }
    >
      <div className="glass rounded-xl p-6 border border-white/10 space-y-6">
        <div>
          <Label htmlFor="name" className="text-foreground">
            {t("prompts.name")}
          </Label>
          <Input
            id="name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={t("prompts.namePlaceholder")}
            className="mt-2"
          />
        </div>

        <div>
          <Label htmlFor="description" className="text-foreground">
            {t("prompts.description")}
          </Label>
          <Input
            id="description"
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder={t("prompts.descriptionPlaceholder")}
            className="mt-2"
          />
        </div>

        <div className="space-y-2">
          <Label className="text-foreground">{t("prompts.shared.label")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("prompts.shared.hint")}
          </p>
          <div className="flex flex-wrap gap-4">
            {shareable.map((app) => (
              <label
                key={app}
                className="flex items-center gap-2 text-sm text-foreground"
              >
                <Checkbox
                  checked={targetApps.includes(app)}
                  onCheckedChange={(v) =>
                    setTargetApps((prev) =>
                      v === true
                        ? [...prev, app]
                        : prev.filter((x) => x !== app),
                    )
                  }
                />
                {t(`apps.${app}`)}
              </label>
            ))}
            {declarativeTargets.map((app) => (
              <label
                key={app.id}
                className="flex items-center gap-2 text-sm text-foreground"
              >
                <Checkbox
                  checked={targetApps.includes(app.id)}
                  onCheckedChange={(v) =>
                    setTargetApps((prev) =>
                      v === true
                        ? [...prev, app.id]
                        : prev.filter((x) => x !== app.id),
                    )
                  }
                />
                {app.name}
              </label>
            ))}
          </div>
        </div>

        <div className="space-y-1">
          <label className="flex items-center gap-2 text-sm text-foreground">
            <Checkbox
              checked={templated}
              onCheckedChange={(v) => setTemplated(v === true)}
            />
            {t("prompts.variables.useInPrompt")}
          </label>
          <p className="text-xs text-muted-foreground">
            {t("prompts.variables.syntax", {
              plain: PLACEHOLDER_EXAMPLE,
              withDefault: DEFAULT_EXAMPLE,
              escape: "\\{{",
            })}
          </p>
        </div>

        <div>
          <Label htmlFor="content" className="block mb-2 text-foreground">
            {t("prompts.content")}
          </Label>
          <MarkdownEditor
            value={content}
            onChange={setContent}
            placeholder={t("prompts.contentPlaceholder", { filename })}
            darkMode={isDarkMode}
            minHeight="167px"
          />
        </div>
      </div>
    </FullScreenPanel>
  );
};

export default PromptFormPanel;
