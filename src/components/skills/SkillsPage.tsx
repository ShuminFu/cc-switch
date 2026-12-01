import { forwardRef } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  RefreshCw,
  Search,
  Loader2,
  Settings,
  type LucideIcon,
} from "lucide-react";
import { SkillCard } from "./SkillCard";
import { RepoManagerPanel } from "./RepoManagerPanel";
import {
  SkillsPageSource,
  SkillsPageProps,
  SkillsPageHandle,
  SKILLSSH_PAGE_SIZE,
  SkillsPageInnerProps,
  useSkillsPageState,
} from "./useSkillsPageState";

export type { SkillsPageHandle, SkillsPageSource };

type SkillsPageHeaderAction = {
  key: string;
  sources: readonly SkillsPageSource[];
  labelKey: string;
  Icon: LucideIcon;
  execute: (page: SkillsPageHandle | null) => void;
};

const SKILLS_PAGE_HEADER_ACTIONS: readonly SkillsPageHeaderAction[] = [
  {
    key: "refresh-repos",
    sources: ["repos"],
    labelKey: "skills.refresh",
    Icon: RefreshCw,
    execute: (page) => page?.refresh(),
  },
  {
    key: "manage-repos",
    sources: ["repos", "skillssh"],
    labelKey: "skills.repoManager",
    Icon: Settings,
    execute: (page) => page?.openRepoManager(),
  },
];

export const getSkillsPageHeaderActions = (source: SkillsPageSource) =>
  SKILLS_PAGE_HEADER_ACTIONS.filter((action) =>
    action.sources.includes(source),
  );

function SkillsPageInner(props: SkillsPageInnerProps) {
  const { t } = useTranslation();
  const {
    repoManagerOpen,
    setRepoManagerOpen,
    searchQuery,
    setSearchQuery,
    filterRepo,
    setFilterRepo,
    filterStatus,
    setFilterStatus,
    setSearchSource,
    skillsShInput,
    setSkillsShInput,
    skillsShQuery,
    setSkillsShOffset,
    accumulatedResults,
    repos,
    fetchingSkillsSh,
    handleSkillsShSearch,
    repoOptions,
    skills,
    isSkillsShInstalled,
    loading,
    toDiscoverableSkill,
    handleInstall,
    handleUninstall,
    handleAddRepo,
    handleRemoveRepo,
    filteredSkills,
    hasMoreSkillsSh,
    searchingSkillsSh,
    effectiveSource,
  } = useSkillsPageState(props);

  return (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden bg-background/50">
      {/* 技能网格（可滚动详情区域） */}
      <div className="flex-1 overflow-y-auto overflow-x-hidden animate-fade-in">
        <div className="py-4">
          {/* 搜索来源切换 + 搜索框 */}
          <div className="mb-6 flex flex-col gap-3 md:flex-row md:items-center">
            {/* 来源切换 */}
            <div className="inline-flex gap-1 rounded-md border border-border-default bg-background p-1 shrink-0">
              <Button
                type="button"
                size="sm"
                variant={effectiveSource === "repos" ? "default" : "ghost"}
                className={
                  effectiveSource === "repos"
                    ? "shadow-xs min-w-[64px]"
                    : "text-muted-foreground hover:text-foreground hover:bg-muted min-w-[64px]"
                }
                onClick={() => setSearchSource("repos")}
              >
                {t("skills.searchSource.repos")}
              </Button>
              <Button
                type="button"
                size="sm"
                variant={effectiveSource === "skillssh" ? "default" : "ghost"}
                className={
                  effectiveSource === "skillssh"
                    ? "shadow-xs min-w-[80px]"
                    : "text-muted-foreground hover:text-foreground hover:bg-muted min-w-[80px]"
                }
                onClick={() => setSearchSource("skillssh")}
              >
                skills.sh
              </Button>
            </div>

            {effectiveSource === "repos" ? (
              <>
                {/* 仓库模式搜索框 */}
                <div className="relative flex-1 min-w-0">
                  <Search className="absolute left-3 top-1/2 -translate-y-1/2 h-4 w-4 text-muted-foreground" />
                  <Input
                    aria-label={t("skills.searchPlaceholder")}
                    type="text"
                    placeholder={t("skills.searchPlaceholder")}
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    className="pl-9 pr-3"
                  />
                </div>
                {/* 仓库筛选 */}
                <div className="w-full md:w-56">
                  <Select value={filterRepo} onValueChange={setFilterRepo}>
                    <SelectTrigger
                      aria-label={t("skills.filter.repo")}
                      className="bg-card border shadow-xs text-foreground"
                    >
                      <SelectValue
                        placeholder={t("skills.filter.repo")}
                        className="text-left truncate"
                      />
                    </SelectTrigger>
                    <SelectContent className="bg-card text-foreground shadow-lg max-h-64 min-w-[var(--radix-select-trigger-width)]">
                      <SelectItem
                        value="all"
                        className="text-left pr-3 [&[data-state=checked]>span:first-child]:hidden"
                      >
                        {t("skills.filter.allRepos")}
                      </SelectItem>
                      {repoOptions.map((repo) => (
                        <SelectItem
                          key={repo}
                          value={repo}
                          className="text-left pr-3 [&[data-state=checked]>span:first-child]:hidden"
                          title={repo}
                        >
                          <span className="truncate block max-w-[200px]">
                            {repo}
                          </span>
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
                {/* 安装状态筛选 */}
                <div className="w-full md:w-36">
                  <Select
                    value={filterStatus}
                    onValueChange={(val) =>
                      setFilterStatus(
                        val as "all" | "installed" | "uninstalled",
                      )
                    }
                  >
                    <SelectTrigger
                      aria-label={t("skills.filter.placeholder")}
                      className="bg-card border shadow-xs text-foreground"
                    >
                      <SelectValue
                        placeholder={t("skills.filter.placeholder")}
                        className="text-left"
                      />
                    </SelectTrigger>
                    <SelectContent className="bg-card text-foreground shadow-lg">
                      <SelectItem
                        value="all"
                        className="text-left pr-3 [&[data-state=checked]>span:first-child]:hidden"
                      >
                        {t("skills.filter.all")}
                      </SelectItem>
                      <SelectItem
                        value="installed"
                        className="text-left pr-3 [&[data-state=checked]>span:first-child]:hidden"
                      >
                        {t("skills.filter.installed")}
                      </SelectItem>
                      <SelectItem
                        value="uninstalled"
                        className="text-left pr-3 [&[data-state=checked]>span:first-child]:hidden"
                      >
                        {t("skills.filter.uninstalled")}
                      </SelectItem>
                    </SelectContent>
                  </Select>
                </div>
                {searchQuery && (
                  <p className="mt-2 text-sm text-muted-foreground">
                    {t("skills.count", { count: filteredSkills.length })}
                  </p>
                )}
              </>
            ) : (
              <>
                {/* skills.sh 搜索框 */}
                <div className="relative flex-1 min-w-0">
                  <Search className="absolute left-3 top-1/2 -translate-y-1/2 h-4 w-4 text-muted-foreground" />
                  <Input
                    aria-label={t("skills.skillssh.searchPlaceholder")}
                    type="text"
                    placeholder={t("skills.skillssh.searchPlaceholder")}
                    value={skillsShInput}
                    onChange={(e) => setSkillsShInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleSkillsShSearch();
                    }}
                    className="pl-9 pr-3"
                  />
                </div>
                <Button
                  size="sm"
                  onClick={handleSkillsShSearch}
                  disabled={skillsShInput.trim().length < 2 || fetchingSkillsSh}
                  className="shrink-0"
                >
                  {fetchingSkillsSh ? (
                    <Loader2 className="h-3.5 w-3.5 mr-1.5 animate-spin" />
                  ) : (
                    <Search className="h-3.5 w-3.5 mr-1.5" />
                  )}
                  {t("skills.search")}
                </Button>
              </>
            )}
          </div>

          {/* 内容区域 */}
          {effectiveSource === "repos" ? (
            /* ===== 仓库模式 ===== */
            loading ? (
              <div className="flex items-center justify-center h-64">
                <RefreshCw className="h-8 w-8 animate-spin text-muted-foreground" />
              </div>
            ) : skills.length === 0 ? (
              <div className="flex flex-col items-center justify-center h-64 text-center">
                <p className="text-lg font-medium text-foreground">
                  {t("skills.empty")}
                </p>
                <p className="mt-2 text-sm text-muted-foreground">
                  {t("skills.emptyDescription")}
                </p>
                <Button
                  variant="link"
                  onClick={() => setRepoManagerOpen(true)}
                  className="mt-3 text-sm font-normal"
                >
                  {t("skills.addRepo")}
                </Button>
              </div>
            ) : filteredSkills.length === 0 ? (
              <div className="flex flex-col items-center justify-center h-48 text-center">
                <p className="text-lg font-medium text-foreground">
                  {t("skills.noResults")}
                </p>
                <p className="mt-2 text-sm text-muted-foreground">
                  {t("skills.emptyDescription")}
                </p>
              </div>
            ) : (
              <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
                {filteredSkills.map((skill) => (
                  <SkillCard
                    key={skill.key}
                    skill={skill}
                    onInstall={handleInstall}
                    onUninstall={handleUninstall}
                  />
                ))}
              </div>
            )
          ) : (
            /* ===== skills.sh 模式 ===== */
            <>
              {searchingSkillsSh ? (
                <div className="flex items-center justify-center h-64">
                  <Loader2 className="h-8 w-8 animate-spin text-muted-foreground" />
                  <span className="ml-3 text-sm text-muted-foreground">
                    {t("skills.skillssh.loading")}
                  </span>
                </div>
              ) : skillsShQuery.length < 2 ? (
                <div className="flex flex-col items-center justify-center h-64 text-center">
                  <Search className="h-12 w-12 text-muted-foreground/70 mb-4" />
                  <p className="text-sm text-muted-foreground">
                    {t("skills.skillssh.searchPlaceholder")}
                  </p>
                </div>
              ) : accumulatedResults.length === 0 ? (
                <div className="flex flex-col items-center justify-center h-48 text-center">
                  <p className="text-lg font-medium text-foreground">
                    {t("skills.skillssh.noResults", {
                      query: skillsShQuery,
                    })}
                  </p>
                </div>
              ) : (
                <>
                  <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
                    {accumulatedResults.map((skill) => {
                      const installed = isSkillsShInstalled(skill);
                      return (
                        <SkillCard
                          key={skill.key}
                          skill={{
                            ...toDiscoverableSkill(skill),
                            installed,
                          }}
                          installs={skill.installs}
                          onInstall={handleInstall}
                          onUninstall={handleUninstall}
                        />
                      );
                    })}
                  </div>

                  {/* 加载更多 + 底部信息 */}
                  <div className="mt-6 flex flex-col items-center gap-2">
                    {hasMoreSkillsSh && (
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={fetchingSkillsSh}
                        onClick={() =>
                          setSkillsShOffset((prev) => prev + SKILLSSH_PAGE_SIZE)
                        }
                      >
                        {fetchingSkillsSh ? (
                          <Loader2 className="h-3.5 w-3.5 mr-1.5 animate-spin" />
                        ) : null}
                        {t("skills.skillssh.loadMore")}
                      </Button>
                    )}
                    <p className="text-xs text-muted-foreground">
                      {t("skills.skillssh.poweredBy")}
                    </p>
                  </div>
                </>
              )}
            </>
          )}
        </div>
      </div>

      {/* 仓库管理面板 */}
      {repoManagerOpen && (
        <RepoManagerPanel
          repos={repos}
          skills={skills}
          onAdd={handleAddRepo}
          onRemove={handleRemoveRepo}
          onClose={() => setRepoManagerOpen(false)}
        />
      )}
    </div>
  );
}

/**
 * Skills 发现面板
 * 用于浏览和安装来自仓库或 skills.sh 的 Skills
 */
export const SkillsPage = forwardRef<SkillsPageHandle, SkillsPageProps>(
  (props, ref) => <SkillsPageInner {...props} pageRef={ref} />,
);

SkillsPage.displayName = "SkillsPage";
