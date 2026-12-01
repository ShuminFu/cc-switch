import { unwrap } from "@/lib/api/invoke";

/**
 * Profile 操作的应用分组（与后端 services/profile.rs 的 ProfileScope 严格对应）
 *
 * 项目实体全应用共享，但快照/应用/当前指针按组进行；Claude Code 与
 * Claude Desktop 的供应商独立切换，因此各自有独立分组。
 */
export type ProfileScope =
  | "claude"
  | "claude-desktop"
  | "codex"
  | "gemini"
  | "grokbuild"
  | "opencode"
  | "openclaw"
  | "hermes";

/**
 * 按 app 分槽的载荷容器（与后端 services/profile.rs 的 PerApp<T> 严格对应）
 */
export interface PerApp<T> {
  claude: T;
  "claude-desktop": T;
  codex: T;
  gemini: T;
  grokbuild: T;
  opencode: T;
  openclaw: T;
  hermes: T;
}

import {
  commands,
  type BundleImportResult,
  type CurrentProfileIds as GeneratedCurrentProfileIds,
  type ProfileDto,
  type ProfilePayload as GeneratedProfilePayload,
  type ProfileStatusDto,
  type ProfilesResponse as GeneratedProfilesResponse,
  type SharedProjectEntry as GeneratedSharedProjectEntry,
  type SharedProjectPublishResult as GeneratedSharedProjectPublishResult,
} from "./bindings/profiles";

// 以下类型由 Rust 生成（REF-02，`src/lib/api/bindings/profiles.ts`），
// 字段改名会直接让 typecheck 失败，不再手写镜像。

/** 项目 Profile 的配置快照（所有槽位 null = 该侧从未拍过快照） */
export type ProfilePayload = GeneratedProfilePayload;
export type Profile = ProfileDto;
/** 每个分组当前激活的项目 id（JSON key 为 camelCase，与 ProfileScope 不同） */
export type CurrentProfileIds = GeneratedCurrentProfileIds;
export type ProfilesResponse = GeneratedProfilesResponse;
/** 当前分组激活项目与实际状态的偏离（PROF-03） */
export type ProfileStatus = ProfileStatusDto;
/** 项目分享包导入结果（FEAT-07） */
export type ProfileBundleImportResult = BundleImportResult;
/** 同步存储共享目录里的项目（FEAT-07） */
export type SharedProject = GeneratedSharedProjectEntry;
export type SharedProjectPublishResult = GeneratedSharedProjectPublishResult;

export const profilesApi = {
  /** 导出去密钥的项目分享包（FEAT-07） */
  async exportBundle(id: string, filePath: string): Promise<string> {
    return await unwrap(commands.exportProfileBundle(id, filePath));
  },

  /** 项目分享链接（去密钥的分享包编码进 ccswitch:// 深链，FEAT-07） */
  async shareLink(id: string): Promise<string> {
    return await unwrap(commands.profileShareLink(id));
  },

  async importBundle(filePath: string): Promise<ProfileBundleImportResult> {
    return await unwrap(commands.importProfileBundle(filePath));
  },

  /** 发布到同步存储（WebDAV / S3）的共享目录；同名项目覆盖（FEAT-07） */
  async publishShared(id: string): Promise<SharedProjectPublishResult> {
    return await unwrap(commands.publishSharedProject(id));
  },

  /** 列出同步存储共享目录里的项目（FEAT-07） */
  async listShared(): Promise<SharedProject[]> {
    return await unwrap(commands.listSharedProjects());
  },

  /** 从同步存储导入共享项目，规则同分享包导入（FEAT-07） */
  async importShared(fileName: string): Promise<ProfileBundleImportResult> {
    return await unwrap(commands.importSharedProject(fileName));
  },

  /** 从同步存储共享目录删除项目（FEAT-07） */
  async unpublishShared(fileName: string): Promise<void> {
    await unwrap(commands.unpublishSharedProject(fileName));
  },

  async status(scope: ProfileScope): Promise<ProfileStatus | null> {
    return await unwrap(commands.getProfileStatus(scope));
  },

  /** 获取所有项目及各分组当前激活项目 id */
  async list(): Promise<ProfilesResponse> {
    return await unwrap(commands.listProfiles());
  },

  /** 创建新项目（只拍发起页所属分组的当前状态，其余分组槽位留空） */
  async create(name: string, scope: ProfileScope): Promise<Profile> {
    return await unwrap(commands.createProfile(name, scope));
  },

  /**
   * 更新项目：重命名（作用于共享实体）和/或以当前状态重拍快照
   * （resnapshot 只覆盖 scope 分组的槽位，其余分组原样保留）
   */
  async update(
    id: string,
    options: { name?: string; resnapshot?: boolean; scope?: ProfileScope },
  ): Promise<Profile> {
    return await unwrap(
      commands.updateProfile(
        id,
        options.name ?? null,
        options.resnapshot ?? null,
        options.scope ?? null,
      ),
    );
  },

  /** 删除项目 */
  async delete(id: string): Promise<void> {
    await unwrap(commands.deleteProfile(id));
  },

  /** 应用项目快照（只作用于发起页所属分组内的应用），返回 warnings */
  async apply(id: string, scope: ProfileScope | "all"): Promise<string[]> {
    // "all"：多应用项目一次应用全部拍过快照的分组（FEAT-06）
    if (scope === "all") {
      return await unwrap(commands.applyProfileAllScopes(id));
    }
    return await unwrap(commands.applyProfile(id, scope));
  },

  /** 不使用项目：仅清除某分组的激活标记，不改动任何配置 */
  async clearCurrent(scope: ProfileScope): Promise<void> {
    await unwrap(commands.clearCurrentProfile(scope));
  },
};
