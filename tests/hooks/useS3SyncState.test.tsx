import type { ReactNode } from "react";
import { renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import { useS3SyncState } from "@/components/settings/sync/useS3SyncState";
import type { S3SyncSettings } from "@/types";

// FIX-16: a saved R2 endpoint must reopen with the R2 preset selected, not
// fall back to "AWS S3".
const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={new QueryClient()}>
    {children}
  </QueryClientProvider>
);

const saved: S3SyncSettings = {
  enabled: true,
  autoSync: false,
  region: "auto",
  bucket: "backups",
  accessKeyId: "id",
  secretAccessKey: "",
  endpoint: "https://0123abcd.r2.cloudflarestorage.com",
  remoteRoot: "cc-switch-sync",
  profile: "default",
};

describe("useS3SyncState", () => {
  it("selects the R2 preset for a saved R2 endpoint after reload", () => {
    const { result } = renderHook(() => useS3SyncState({ s3Config: saved }), {
      wrapper,
    });
    expect(result.current.presetId).toBe("s3-r2");
  });

  it("switches the preset when the saved settings arrive after mount", () => {
    const { result, rerender } = renderHook(
      ({ cfg }: { cfg?: S3SyncSettings }) => useS3SyncState({ s3Config: cfg }),
      {
        wrapper,
        initialProps: { cfg: undefined as S3SyncSettings | undefined },
      },
    );
    expect(result.current.presetId).toBe("aws-s3");
    rerender({ cfg: saved });
    expect(result.current.presetId).toBe("s3-r2");
  });
});
