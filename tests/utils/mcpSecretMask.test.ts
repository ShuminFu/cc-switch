import { describe, expect, it } from "vitest";
import {
  SECRET_MASK,
  isSecretKeyName,
  maskSpecSecrets,
  unmaskSpecSecrets,
} from "@/utils/mcpSecretMask";

describe("mcpSecretMask (MCP-F2)", () => {
  it("recognises the same key names as the backend", () => {
    for (const k of [
      "GITHUB_TOKEN",
      "api_key",
      "X-Api-Key",
      "Authorization",
      "CLIENT_SECRET",
      "DB_PASSWORD",
    ]) {
      expect(isSecretKeyName(k)).toBe(true);
    }
    for (const k of ["MAX_TOKENS", "DEBUG", "PATH", "Accept"]) {
      expect(isSecretKeyName(k)).toBe(false);
    }
  });

  it("masks only secret env values and headers and restores them", () => {
    const spec = {
      type: "stdio",
      command: "npx",
      env: { GITHUB_TOKEN: "ghp_1", DEBUG: "1", EMPTY_TOKEN: "" },
      headers: { Authorization: "Bearer x", Accept: "json" },
    };
    const { spec: masked, originals } = maskSpecSecrets(spec);
    expect(masked.env).toEqual({
      GITHUB_TOKEN: SECRET_MASK,
      DEBUG: "1",
      EMPTY_TOKEN: "",
    });
    expect(masked.headers).toEqual({
      Authorization: SECRET_MASK,
      Accept: "json",
    });
    expect(JSON.stringify(masked)).not.toContain("ghp_1");
    expect(spec.env.GITHUB_TOKEN).toBe("ghp_1");

    const { spec: restored, missing } = unmaskSpecSecrets(masked, originals);
    expect(missing).toEqual([]);
    expect(restored).toEqual(spec);
  });

  it("keeps edited values and reports masks that lost their original", () => {
    const { spec: masked, originals } = maskSpecSecrets({
      env: { API_KEY: "old" },
    });
    const edited = {
      ...masked,
      env: { API_KEY: "new", RENAMED_KEY: SECRET_MASK },
    };
    const { spec, missing } = unmaskSpecSecrets(edited, originals);
    expect(spec.env).toEqual({ API_KEY: "new", RENAMED_KEY: SECRET_MASK });
    expect(missing).toEqual(["RENAMED_KEY"]);
  });

  it("does not mask ${secret:NAME} shared-secret references", () => {
    const spec = {
      env: { API_KEY: "${secret:SHARED}" },
      headers: { Authorization: "Bearer ${secret:GH}" },
    };
    expect(maskSpecSecrets(spec)).toEqual({ spec, originals: {} });
  });

  it("leaves specs without env or headers unchanged", () => {
    const spec = { type: "http", url: "https://x" };
    expect(maskSpecSecrets(spec)).toEqual({ spec, originals: {} });
  });
});
