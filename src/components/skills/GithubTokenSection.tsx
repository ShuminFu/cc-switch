import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Eye, EyeOff, KeyRound } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { skillsApi, type SkillTokenStatus } from "@/lib/api/skills";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * GitHub token for private skill repositories (SKILL-F2). The token is
 * write-only from the UI: only whether one is configured (and where) is read
 * back, never the value.
 */
export function GithubTokenSection() {
  const { t } = useTranslation();
  const [status, setStatus] = useState<SkillTokenStatus | null>(null);
  const [token, setToken] = useState("");
  const [reveal, setReveal] = useState(false);
  const [saving, setSaving] = useState(false);

  const refresh = () =>
    skillsApi
      .getGithubTokenStatus()
      .then(setStatus)
      .catch(() => setStatus(null));

  useEffect(() => {
    void refresh();
  }, []);

  const save = async (value: string | null) => {
    setSaving(true);
    try {
      await skillsApi.setGithubToken(value);
      setToken("");
      setReveal(false);
      toast.success(
        value ? t("skills.token.saved") : t("skills.token.removed"),
        { closeButton: true },
      );
      await refresh();
    } catch (e) {
      toast.error(t("skills.token.saveFailed"), {
        description: extractErrorMessage(e),
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-3 glass-card rounded-xl p-6">
      <h3 className="flex items-center gap-2 text-base font-semibold text-foreground">
        <KeyRound size={16} />
        {t("skills.token.title")}
      </h3>
      <p className="text-sm text-muted-foreground">
        {t("skills.token.description")}
      </p>
      <div className="text-sm" data-testid="skill-token-status">
        {status?.configured
          ? status.inKeychain
            ? t("skills.token.configuredKeychain")
            : t("skills.token.configuredDatabase")
          : t("skills.token.notConfigured")}
      </div>
      <div>
        <Label htmlFor="skill-github-token" className="text-foreground">
          {status?.configured
            ? t("skills.token.replace")
            : t("skills.token.label")}
        </Label>
        <div className="mt-2 flex gap-2">
          <div className="relative flex-1">
            <Input
              id="skill-github-token"
              type={reveal ? "text" : "password"}
              autoComplete="off"
              spellCheck={false}
              value={token}
              onChange={(e) => setToken(e.target.value)}
              placeholder="ghp_… / github_pat_…"
              className="pr-9"
            />
            <button
              type="button"
              className="absolute right-2 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
              onClick={() => setReveal((r) => !r)}
              title={reveal ? t("skills.token.hide") : t("skills.token.show")}
            >
              {reveal ? <EyeOff size={14} /> : <Eye size={14} />}
            </button>
          </div>
          <Button
            onClick={() => save(token.trim())}
            disabled={saving || !token.trim()}
          >
            {t("common.save")}
          </Button>
          {status?.configured && (
            <Button
              variant="outline"
              onClick={() => save(null)}
              disabled={saving}
            >
              {t("skills.token.remove")}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
