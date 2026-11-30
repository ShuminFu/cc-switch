import type { RemoteSnapshotInfo } from "@/types";

// REF-21：同步区块（WebDAV / S3 各一份）的操作 + 确认框状态机。
// 原先由 actionState / dialogType / remoteInfo 三个独立 useState 拼出，
// 确认上传/下载时要连续调用多个 setter，容易出现中间态。

export type SyncAction =
  | "idle"
  | "testing"
  | "saving"
  | "uploading"
  | "downloading"
  | "fetching_remote";

export type SyncDialog = "upload" | "download" | "mutual_exclusion" | null;

export interface SyncFlowState {
  action: SyncAction;
  dialog: SyncDialog;
  remoteInfo: RemoteSnapshotInfo | null;
}

export type SyncFlowEvent =
  /** 开始一个后台操作（测试 / 保存 / 拉取远端信息 …） */
  | { type: "start"; action: Exclude<SyncAction, "idle"> }
  /** 后台操作结束（成功或失败） */
  | { type: "finish" }
  /** 打开确认框，同时记录远端快照信息（无远端数据时为 null） */
  | {
      type: "openDialog";
      dialog: Exclude<SyncDialog, null>;
      remoteInfo?: RemoteSnapshotInfo | null;
    }
  /** 关闭确认框并丢弃远端信息 */
  | { type: "closeDialog" }
  /** 用户确认上传/下载：关闭确认框并进入传输态（原子完成） */
  | { type: "confirm"; action: "uploading" | "downloading" };

export const initialSyncFlowState: SyncFlowState = {
  action: "idle",
  dialog: null,
  remoteInfo: null,
};

export function syncFlowReducer(
  state: SyncFlowState,
  event: SyncFlowEvent,
): SyncFlowState {
  switch (event.type) {
    case "start":
      return { ...state, action: event.action };
    case "finish":
      return state.action === "idle" ? state : { ...state, action: "idle" };
    case "openDialog":
      return {
        ...state,
        dialog: event.dialog,
        remoteInfo: event.remoteInfo ?? null,
      };
    case "closeDialog":
      return state.dialog === null && state.remoteInfo === null
        ? state
        : { ...state, dialog: null, remoteInfo: null };
    case "confirm":
      return { action: event.action, dialog: null, remoteInfo: null };
  }
}

/** 是否有后台操作进行中（用于禁用按钮，防止并发的上传/下载） */
export const isSyncBusy = (state: SyncFlowState): boolean =>
  state.action !== "idle";
