import { describe, expect, it } from "vitest";
import { detectS3Preset } from "@/components/settings/WebdavSyncSection";

describe("detectS3Preset", () => {
  it("detects known providers from the endpoint", () => {
    expect(detectS3Preset("")).toBe("aws-s3");
    expect(detectS3Preset(undefined)).toBe("aws-s3");
    expect(detectS3Preset("https://abc.r2.cloudflarestorage.com")).toBe(
      "s3-r2",
    );
    expect(detectS3Preset("https://oss-cn-hangzhou.aliyuncs.com")).toBe(
      "s3-oss",
    );
    expect(detectS3Preset("https://cos.ap-guangzhou.myqcloud.com")).toBe(
      "s3-cos",
    );
    expect(detectS3Preset("https://obs.cn-north-4.myhuaweicloud.com")).toBe(
      "s3-obs",
    );
    expect(detectS3Preset("http://localhost:9000")).toBe("s3-minio");
    expect(detectS3Preset("https://s3.example.internal")).toBe("s3-custom");
  });
});
