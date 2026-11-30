import { describe, expect, it } from "vitest";
import { syncReinitReason } from "@/lib/syncConflict";

describe("re-initialise remote detection (CCS-403/CCS-404)", () => {
  it("recognises the backend codes that need an explicit re-init", () => {
    expect(
      syncReinitReason(
        "[sync.passphrase_mismatch] 本机口令无法解锁远端 (passphrase mismatch)",
      ),
    ).toBe("sync.passphrase_mismatch");
    expect(
      syncReinitReason(new Error("[sync.remote_unencrypted] plaintext remote")),
    ).toBe("sync.remote_unencrypted");
  });

  it("ignores other errors", () => {
    expect(syncReinitReason("[sync.wrong_passphrase] wrong")).toBeNull();
    expect(syncReinitReason("[SYNC_CONFLICT] remote changed")).toBeNull();
    expect(syncReinitReason(undefined)).toBeNull();
  });
});
