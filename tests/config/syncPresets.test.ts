import { describe, expect, it } from "vitest";
import { S3_PRESETS, WEBDAV_PRESETS, detectPreset } from "@/config/syncPresets";

describe("sync presets (REF-21)", () => {
  it("detects WebDAV providers from the URL", () => {
    expect(detectPreset("https://dav.jianguoyun.com/dav/")).toBe("jianguoyun");
    expect(detectPreset("https://cloud.example/remote.php/dav/files/me/")).toBe(
      "nextcloud",
    );
    expect(detectPreset("http://10.0.0.2:5005/")).toBe("synology");
    expect(detectPreset("https://other.example/dav")).toBe("custom");
    expect(detectPreset("")).toBe("custom");
  });

  it("keeps a custom entry last in both preset lists", () => {
    expect(WEBDAV_PRESETS.at(-1)?.id).toBe("custom");
    expect(S3_PRESETS.at(-1)?.id).toBe("s3-custom");
    expect(new Set(S3_PRESETS.map((p) => p.id)).size).toBe(S3_PRESETS.length);
  });
});
