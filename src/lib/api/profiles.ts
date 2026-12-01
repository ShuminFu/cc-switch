import { typedInvoke } from "./commands";
import type {
  Profile,
  ProfileScope,
  ProfilesResponse,
} from "@/types/generated/ipc";
export type {
  CurrentProfileIds,
  PerApp,
  Profile,
  ProfilePayload,
  ProfileScope,
  ProfilesResponse,
} from "@/types/generated/ipc";

export const profilesApi = {
  /**
   * 获取所有项目及各分组当前激活项目 id
   */
  async list(): Promise<ProfilesResponse> {
    return await typedInvoke("list_profiles");
  },

  /**
   * 创建新项目（只拍发起页所属分组的当前状态，其余分组槽位留空）
   */
  async create(name: string, scope: ProfileScope): Promise<Profile> {
    return await typedInvoke("create_profile", { name, scope });
  },

  /**
   * 更新项目：重命名（作用于共享实体）和/或以当前状态重拍快照
   * （resnapshot 只覆盖 scope 分组的槽位，其余分组原样保留）
   */
  async update(
    id: string,
    options: { name?: string; resnapshot?: boolean; scope?: ProfileScope },
  ): Promise<Profile> {
    return await typedInvoke("update_profile", {
      id,
      name: options.name,
      resnapshot: options.resnapshot,
      scope: options.scope,
    });
  },

  /**
   * 删除项目
   */
  async delete(id: string): Promise<void> {
    return await typedInvoke("delete_profile", { id });
  },

  /**
   * 应用项目快照（只作用于发起页所属分组内的应用），返回 warnings
   * （best-effort，部分失败不中断）
   */
  async apply(id: string, scope: ProfileScope): Promise<string[]> {
    return await typedInvoke("apply_profile", { id, scope });
  },

  /**
   * 不使用项目：仅清除某分组的激活标记，不改动任何配置
   */
  async clearCurrent(scope: ProfileScope): Promise<void> {
    return await typedInvoke("clear_current_profile", { scope });
  },
};
