import { describe, expect, it } from "vitest";
import {
  initialSyncFlowState,
  isSyncBusy,
  syncFlowReducer,
  type SyncFlowEvent,
  type SyncFlowState,
} from "@/components/settings/sync/syncFlowReducer";
import type { RemoteSnapshotInfo } from "@/types";

const info = {
  deviceName: "laptop",
  compatible: true,
} as unknown as RemoteSnapshotInfo;
const run = (
  events: SyncFlowEvent[],
  from: SyncFlowState = initialSyncFlowState,
) => events.reduce(syncFlowReducer, from);

describe("syncFlowReducer (REF-21)", () => {
  it("start / finish toggles the busy state", () => {
    const testing = run([{ type: "start", action: "testing" }]);
    expect(testing.action).toBe("testing");
    expect(isSyncBusy(testing)).toBe(true);
    const done = run([{ type: "finish" }], testing);
    expect(done).toEqual(initialSyncFlowState);
    expect(isSyncBusy(done)).toBe(false);
  });

  it("finish and closeDialog are no-ops when already idle/closed (same object)", () => {
    expect(syncFlowReducer(initialSyncFlowState, { type: "finish" })).toBe(
      initialSyncFlowState,
    );
    expect(syncFlowReducer(initialSyncFlowState, { type: "closeDialog" })).toBe(
      initialSyncFlowState,
    );
  });

  it("upload flow: fetch remote → dialog with info → confirm → uploading → idle", () => {
    const fetching = run([{ type: "start", action: "fetching_remote" }]);
    const dialog = run(
      [
        { type: "openDialog", dialog: "upload", remoteInfo: info },
        { type: "finish" },
      ],
      fetching,
    );
    expect(dialog).toEqual({
      action: "idle",
      dialog: "upload",
      remoteInfo: info,
    });

    const uploading = run([{ type: "confirm", action: "uploading" }], dialog);
    expect(uploading).toEqual({
      action: "uploading",
      dialog: null,
      remoteInfo: null,
    });
    expect(run([{ type: "finish" }], uploading)).toEqual(initialSyncFlowState);
  });

  it("upload to an empty remote opens the dialog without remote info", () => {
    const state = run([
      { type: "openDialog", dialog: "upload", remoteInfo: null },
    ]);
    expect(state).toEqual({
      action: "idle",
      dialog: "upload",
      remoteInfo: null,
    });
  });

  it("download flow mirrors upload; cancelling clears the remote info", () => {
    const dialog = run([
      { type: "openDialog", dialog: "download", remoteInfo: info },
    ]);
    expect(dialog.dialog).toBe("download");
    expect(run([{ type: "closeDialog" }], dialog)).toEqual(
      initialSyncFlowState,
    );
    expect(run([{ type: "confirm", action: "downloading" }], dialog)).toEqual({
      action: "downloading",
      dialog: null,
      remoteInfo: null,
    });
  });

  it("the mutual-exclusion prompt carries no remote info", () => {
    const withInfo = run([
      { type: "openDialog", dialog: "download", remoteInfo: info },
    ]);
    const state = run(
      [{ type: "openDialog", dialog: "mutual_exclusion" }],
      withInfo,
    );
    expect(state).toEqual({
      action: "idle",
      dialog: "mutual_exclusion",
      remoteInfo: null,
    });
  });
});
