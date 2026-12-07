import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import { describeDownloadResult } from "@/lib/syncResult";

const t = ((key: string, options?: Record<string, unknown>) =>
  options ? `${key} ${JSON.stringify(options)}` : key) as unknown as TFunction;

describe("describeDownloadResult", () => {
  it.each(["webdavSync", "s3Sync"] as const)(
    "reports a plain success for %s without a warning",
    (provider) => {
      expect(
        describeDownloadResult({ status: "downloaded" }, provider, t),
      ).toEqual({
        level: "success",
        message: `settings.${provider}.downloadSuccess`,
      });
      expect(describeDownloadResult(undefined, provider, t)).toEqual({
        level: "success",
        message: `settings.${provider}.downloadSuccess`,
      });
    },
  );

  it.each(["webdavSync", "s3Sync"] as const)(
    "reports a warning with the backend text for %s",
    (provider) => {
      expect(
        describeDownloadResult(
          { status: "downloaded", warning: "boom" },
          provider,
          t,
        ),
      ).toEqual({
        level: "warning",
        message: `settings.${provider}.downloadPartialSuccess {"warning":"boom"}`,
      });
    },
  );

  it("ignores an empty warning", () => {
    expect(
      describeDownloadResult(
        { status: "downloaded", warning: "  " },
        "webdavSync",
        t,
      ).level,
    ).toBe("success");
  });
});
