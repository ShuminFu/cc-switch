import {
  useState,
  useMemo,
  useEffect,
  useImperativeHandle,
  type ForwardedRef,
} from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  useDiscoverableSkills,
  useInstalledSkills,
  useInstallSkill,
  useSkillRepos,
  useAddSkillRepo,
  useRemoveSkillRepo,
  useSearchSkillsSh,
} from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
import type {
  DiscoverableSkill,
  SkillRepo,
  SkillsShDiscoverableSkill,
} from "@/lib/api/skills";
import { formatSkillError } from "@/lib/errors/skillErrorParser";
import { logger } from "@/lib/log";

export type SkillsPageSource = "repos" | "skillssh";

export interface SkillsPageProps {
  initialApp?: AppId;
  onSourceChange?: (source: SkillsPageSource) => void;
}

export interface SkillsPageHandle {
  refresh: () => void;
  openRepoManager: () => void;
}

export const SKILLSSH_PAGE_SIZE = 20;

export type SkillsPageInnerProps = SkillsPageProps & {
  pageRef: ForwardedRef<SkillsPageHandle>;
};

/** REF-26: state and handlers of `SkillsPageInner`. */
export function useSkillsPageState({
  initialApp = "claude",
  onSourceChange,
  pageRef: ref,
}: SkillsPageInnerProps) {
  const { t } = useTranslation();
  const [repoManagerOpen, setRepoManagerOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [filterRepo, setFilterRepo] = useState<string>("all");
  const [filterStatus, setFilterStatus] = useState<
    "all" | "installed" | "uninstalled"
  >("all");

  // skills.sh 搜索状态
  const [searchSource, setSearchSource] = useState<SkillsPageSource>("repos");
  const [skillsShInput, setSkillsShInput] = useState("");
  const [skillsShQuery, setSkillsShQuery] = useState("");
  const [skillsShOffset, setSkillsShOffset] = useState(0);
  const [accumulatedResults, setAccumulatedResults] = useState<
    SkillsShDiscoverableSkill[]
  >([]);

  // currentApp 用于安装时的默认应用
  const currentApp = initialApp;

  // Queries
  const {
    data: discoverableSkills,
    isLoading: loadingDiscoverable,
    isFetching: fetchingDiscoverable,
    refetch: refetchDiscoverable,
  } = useDiscoverableSkills();
  const { data: installedSkills } = useInstalledSkills();
  const { data: repos = [], refetch: refetchRepos } = useSkillRepos();

  // skills.sh 搜索
  const {
    data: skillsShResult,
    isLoading: loadingSkillsSh,
    isFetching: fetchingSkillsSh,
    isPlaceholderData: placeholderSkillsSh,
  } = useSearchSkillsSh(skillsShQuery, SKILLSSH_PAGE_SIZE, skillsShOffset);

  // 当搜索结果返回时累积
  useEffect(() => {
    if (skillsShResult && !placeholderSkillsSh) {
      if (skillsShOffset === 0) {
        setAccumulatedResults(skillsShResult.skills);
      } else {
        setAccumulatedResults((prev) => [...prev, ...skillsShResult.skills]);
      }
    }
  }, [skillsShResult, skillsShOffset, placeholderSkillsSh]);

  // 手动提交搜索
  const handleSkillsShSearch = () => {
    const trimmed = skillsShInput.trim();
    if (trimmed.length < 2) return;
    if (trimmed === skillsShQuery && skillsShOffset === 0) return;
    setSkillsShOffset(0);
    setAccumulatedResults([]);
    setSkillsShQuery(trimmed);
  };

  // Mutations
  const installMutation = useInstallSkill();
  const addRepoMutation = useAddSkillRepo();
  const removeRepoMutation = useRemoveSkillRepo();

  // 已安装的 skill key 集合（使用 directory + repoOwner + repoName 组合判断）
  const installedKeys = useMemo(() => {
    if (!installedSkills) return new Set<string>();
    return new Set(
      installedSkills.map((s) => {
        // 构建唯一 key：directory + repoOwner + repoName
        const owner = s.repoOwner?.toLowerCase() || "";
        const name = s.repoName?.toLowerCase() || "";
        return `${s.directory.toLowerCase()}:${owner}:${name}`;
      }),
    );
  }, [installedSkills]);

  type DiscoverableSkillItem = DiscoverableSkill & { installed: boolean };

  // 从可发现技能中提取所有仓库选项
  const repoOptions = useMemo(() => {
    if (!discoverableSkills) return [];
    const repoSet = new Set<string>();
    discoverableSkills.forEach((s) => {
      if (s.repoOwner && s.repoName) {
        repoSet.add(`${s.repoOwner}/${s.repoName}`);
      }
    });
    return Array.from(repoSet).sort();
  }, [discoverableSkills]);

  // 为发现列表补齐 installed 状态，供 SkillCard 使用
  const skills: DiscoverableSkillItem[] = useMemo(() => {
    if (!discoverableSkills) return [];
    return discoverableSkills.map((d) => {
      // 同时处理 / 和 \ 路径分隔符（兼容 Windows 和 Unix）
      const installName =
        d.directory.split(/[/\\]/).pop()?.toLowerCase() ||
        d.directory.toLowerCase();
      // 使用 directory + repoOwner + repoName 组合判断是否已安装
      const key = `${installName}:${d.repoOwner.toLowerCase()}:${d.repoName.toLowerCase()}`;
      return {
        ...d,
        installed: installedKeys.has(key),
      };
    });
  }, [discoverableSkills, installedKeys]);

  // 检查 skills.sh 结果的安装状态
  const isSkillsShInstalled = (skill: SkillsShDiscoverableSkill): boolean => {
    const key = `${skill.directory.toLowerCase()}:${skill.repoOwner.toLowerCase()}:${skill.repoName.toLowerCase()}`;
    return installedKeys.has(key);
  };

  const loading =
    searchSource === "repos"
      ? loadingDiscoverable || fetchingDiscoverable
      : false;

  useImperativeHandle(ref, () => ({
    refresh: () => {
      void refetchDiscoverable();
      void refetchRepos();
    },
    openRepoManager: () => setRepoManagerOpen(true),
  }));

  // skills.sh 结果转为 DiscoverableSkill（复用现有安装流程）
  const toDiscoverableSkill = (
    s: SkillsShDiscoverableSkill,
  ): DiscoverableSkill => ({
    key: s.key,
    name: s.name,
    description: "",
    directory: s.directory,
    repoOwner: s.repoOwner,
    repoName: s.repoName,
    repoBranch: s.repoBranch,
    readmeUrl: s.readmeUrl,
  });

  const handleInstall = async (key: string) => {
    let skill: DiscoverableSkill | undefined;

    if (searchSource === "skillssh") {
      const found = accumulatedResults.find((s) => s.key === key);
      if (found) {
        skill = toDiscoverableSkill(found);
      }
    } else {
      skill = discoverableSkills?.find((s) => s.key === key);
    }

    if (!skill) {
      toast.error(t("skills.notFound"));
      return;
    }

    try {
      await installMutation.mutateAsync({
        skill,
        currentApp,
      });
      toast.success(t("skills.installSuccess", { name: skill.name }), {
        closeButton: true,
      });
    } catch (error) {
      const errorMessage =
        error instanceof Error ? error.message : String(error);
      const { title, description } = formatSkillError(
        errorMessage,
        t,
        "skills.installFailed",
      );
      toast.error(title, {
        description,
        duration: 10000,
      });
      logger.error("Install skill failed:", error);
    }
  };

  const handleUninstall = async (_directory: string) => {
    // 在发现面板中，不支持卸载，需要在主面板中操作
    toast.info(t("skills.uninstallInMainPanel"));
  };

  const handleAddRepo = async (repo: SkillRepo) => {
    try {
      await addRepoMutation.mutateAsync(repo);
      // Await discovery so we can report the real count
      const { data: freshSkills } = await refetchDiscoverable();
      const count =
        freshSkills?.filter(
          (s) =>
            s.repoOwner === repo.owner &&
            s.repoName === repo.name &&
            (s.repoBranch || "main") === (repo.branch || "main"),
        ).length ?? 0;
      toast.success(
        t("skills.repo.addSuccess", {
          owner: repo.owner,
          name: repo.name,
          count,
        }),
        { closeButton: true },
      );
    } catch (error) {
      toast.error(t("common.error"), {
        description: String(error),
      });
    }
  };

  const handleRemoveRepo = async (owner: string, name: string) => {
    try {
      await removeRepoMutation.mutateAsync({ owner, name });
      toast.success(t("skills.repo.removeSuccess", { owner, name }), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(t("common.error"), {
        description: String(error),
      });
    }
  };

  // 过滤技能列表（仓库模式）
  const filteredSkills = useMemo(() => {
    // 按仓库筛选
    const byRepo = skills.filter((skill) => {
      if (filterRepo === "all") return true;
      const skillRepo = `${skill.repoOwner}/${skill.repoName}`;
      return skillRepo === filterRepo;
    });

    // 按安装状态筛选
    const byStatus = byRepo.filter((skill) => {
      if (filterStatus === "installed") return skill.installed;
      if (filterStatus === "uninstalled") return !skill.installed;
      return true;
    });

    // 按搜索关键词筛选
    if (!searchQuery.trim()) return byStatus;

    const query = searchQuery.toLowerCase();
    return byStatus.filter((skill) => {
      const name = skill.name?.toLowerCase() || "";
      const repo =
        skill.repoOwner && skill.repoName
          ? `${skill.repoOwner}/${skill.repoName}`.toLowerCase()
          : "";

      return name.includes(query) || repo.includes(query);
    });
  }, [skills, searchQuery, filterRepo, filterStatus]);

  // 是否有更多 skills.sh 结果
  const hasMoreSkillsSh =
    skillsShResult && accumulatedResults.length < skillsShResult.totalCount;
  const searchingSkillsSh =
    (loadingSkillsSh || fetchingSkillsSh) && accumulatedResults.length === 0;

  // 无仓库配置时默认切换到 skills.sh；仓库发现结果为空时仍保留仓库视图，方便手动刷新重试。
  const effectiveSource =
    searchSource === "repos" && repos.length === 0 && !loading
      ? "skillssh"
      : searchSource;

  useEffect(() => {
    onSourceChange?.(effectiveSource);
  }, [effectiveSource, onSourceChange]);

  return {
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
  };
}
