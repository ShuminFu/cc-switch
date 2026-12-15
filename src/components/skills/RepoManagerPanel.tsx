import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Trash2, ExternalLink, Plus } from "lucide-react";
import { settingsApi } from "@/lib/api";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import type { DiscoverableSkill, SkillRepo } from "@/lib/api/skills";
import { extractErrorMessage } from "@/utils/errorUtils";

interface RepoManagerPanelProps {
  repos: SkillRepo[];
  skills: DiscoverableSkill[];
  /** Rejects when the repository could not be added. */
  onAdd: (repo: SkillRepo) => Promise<void>;
  onRemove: (owner: string, name: string) => Promise<void>;
  onClose: () => void;
}

export function RepoManagerPanel({
  repos,
  skills,
  onAdd,
  onRemove,
  onClose,
}: RepoManagerPanelProps) {
  const { t } = useTranslation();
  const [repoUrl, setRepoUrl] = useState("");
  const [branch, setBranch] = useState("");
  // The Branch field holds what the URL gave, not something typed there.
  const [branchFromUrl, setBranchFromUrl] = useState(false);
  const [error, setError] = useState("");
  const [adding, setAdding] = useState(false);
  const addingRef = useRef(false);

  const getSkillCount = (repo: SkillRepo) =>
    skills.filter(
      (skill) =>
        skill.repoOwner === repo.owner &&
        skill.repoName === repo.name &&
        (skill.repoBranch || "main") === (repo.branch || "main"),
    ).length;

  // Accepts `owner/name` or a GitHub URL as copied from the browser: a
  // trailing slash, a `.git` suffix and a `/tree/<branch>` path are fine.
  // `/tree/a/b` is a folder on branch `a` or a branch named `a/b`, so the
  // first segment is used and `moreAfterBranch` asks the user to check it.
  const parseRepoUrl = (
    url: string,
  ): {
    owner: string;
    name: string;
    branch?: string;
    moreAfterBranch?: boolean;
  } | null => {
    let cleaned = url.trim();
    cleaned = cleaned.replace(/^https?:\/\/github\.com\//, "");
    cleaned = cleaned.replace(/\/+$/, "");

    const parts = cleaned.split("/");
    let urlBranch: string | undefined;
    let moreAfterBranch = false;
    if (parts.length >= 4 && parts[2] === "tree" && parts[3]) {
      urlBranch = parts[3];
      moreAfterBranch = parts.length > 4;
      parts.length = 2;
    }
    if (parts.length === 2) {
      const owner = parts[0];
      const name = parts[1].replace(/\.git$/, "");
      if (owner && name) {
        return { owner, name, branch: urlBranch, moreAfterBranch };
      }
    }

    return null;
  };

  // A `/tree/` URL fills the Branch field unless a branch was typed there.
  const handleUrlChange = (value: string) => {
    setRepoUrl(value);
    if (branch && !branchFromUrl) return;
    const urlBranch = parseRepoUrl(value)?.branch ?? "";
    setBranch(urlBranch);
    setBranchFromUrl(urlBranch !== "");
  };
  const showBranchFromUrlHint =
    branchFromUrl && !!parseRepoUrl(repoUrl)?.moreAfterBranch;

  const handleAdd = async () => {
    if (addingRef.current) return;
    setError("");

    const parsed = parseRepoUrl(repoUrl);
    if (!parsed) {
      setError(t("skills.repo.invalidUrl"));
      return;
    }

    addingRef.current = true;
    setAdding(true);
    try {
      await onAdd({
        owner: parsed.owner,
        name: parsed.name,
        branch: branch || parsed.branch || "main",
        enabled: true,
      });

      setRepoUrl("");
      setBranch("");
      setBranchFromUrl(false);
    } catch (e) {
      setError(extractErrorMessage(e) || t("skills.repo.addFailed"));
    } finally {
      addingRef.current = false;
      setAdding(false);
    }
  };

  const handleOpenRepo = async (owner: string, name: string) => {
    try {
      await settingsApi.openExternal(`https://github.com/${owner}/${name}`);
    } catch (error) {
      console.error("Failed to open URL:", error);
    }
  };

  return (
    <FullScreenPanel
      isOpen={true}
      title={t("skills.repo.title")}
      onClose={onClose}
    >
      {/* 添加仓库表单 */}
      <div className="space-y-4 glass-card rounded-xl p-6">
        <h3 className="text-base font-semibold text-foreground">
          {t("skills.addRepo")}
        </h3>
        <div className="space-y-4">
          <div>
            <Label htmlFor="repo-url" className="text-foreground">
              {t("skills.repo.url")}
            </Label>
            <Input
              id="repo-url"
              placeholder={t("skills.repo.urlPlaceholder")}
              value={repoUrl}
              onChange={(e) => handleUrlChange(e.target.value)}
              className="mt-2"
            />
          </div>
          <div>
            <Label htmlFor="branch" className="text-foreground">
              {t("skills.repo.branch")}
            </Label>
            <Input
              id="branch"
              placeholder={t("skills.repo.branchPlaceholder")}
              value={branch}
              onChange={(e) => {
                setBranch(e.target.value);
                setBranchFromUrl(false);
              }}
              aria-describedby={
                showBranchFromUrlHint ? "branch-from-url" : undefined
              }
              className="mt-2"
            />
            {showBranchFromUrlHint && (
              <p
                id="branch-from-url"
                className="mt-1 text-xs text-muted-foreground"
              >
                {t("skills.repo.branchFromUrl")}
              </p>
            )}
          </div>
          {error && (
            <p className="text-sm text-red-600 dark:text-red-400">{error}</p>
          )}
          <Button
            onClick={handleAdd}
            disabled={adding}
            className="bg-primary text-primary-foreground hover:bg-primary/90"
            type="button"
          >
            <Plus className="h-4 w-4 mr-2" />
            {t("skills.repo.add")}
          </Button>
        </div>
      </div>

      {/* 仓库列表 */}
      <div className="space-y-4">
        <h3 className="text-base font-semibold text-foreground">
          {t("skills.repo.list")}
        </h3>
        {repos.length === 0 ? (
          <div className="text-center py-12 glass-card rounded-xl">
            <p className="text-sm text-muted-foreground">
              {t("skills.repo.empty")}
            </p>
          </div>
        ) : (
          <div className="space-y-3">
            {repos.map((repo) => (
              <div
                key={`${repo.owner}/${repo.name}`}
                className="flex items-center justify-between glass-card rounded-xl px-4 py-3"
              >
                <div>
                  <div className="text-sm font-medium text-foreground">
                    {repo.owner}/{repo.name}
                  </div>
                  <div className="mt-1 text-xs text-muted-foreground">
                    {t("skills.repo.branch")}: {repo.branch || "main"}
                    <span className="ml-3 inline-flex items-center rounded-full border border-border-default px-2 py-0.5 text-[11px]">
                      {t("skills.repo.skillCount", {
                        count: getSkillCount(repo),
                      })}
                    </span>
                  </div>
                </div>
                <div className="flex gap-2">
                  <Button
                    variant="ghost"
                    size="icon"
                    type="button"
                    onClick={() => handleOpenRepo(repo.owner, repo.name)}
                    title={t("common.view", { defaultValue: "查看" })}
                    className="hover:bg-black/5 dark:hover:bg-white/5"
                  >
                    <ExternalLink className="h-4 w-4" />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon"
                    type="button"
                    onClick={() => onRemove(repo.owner, repo.name)}
                    title={t("common.delete")}
                    className="hover:text-red-500 hover:bg-red-100 dark:hover:text-red-400 dark:hover:bg-red-500/10"
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </FullScreenPanel>
  );
}
