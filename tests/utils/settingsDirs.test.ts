import { describe, expect, it } from "vitest";
import {
  CONFIG_DIR_FIELDS,
  DIRECTORY_KEY_TO_SETTINGS_FIELD,
  getDirectoryOverrides,
  haveConfigDirsChanged,
  sanitizeConfigDirs,
  sanitizeDir,
} from "@/utils/settingsDirs";

describe("settingsDirs", () => {
  it("lists every app config dir field, including hermes", () => {
    expect([...CONFIG_DIR_FIELDS].sort()).toEqual(
      [
        "claudeConfigDir",
        "codexConfigDir",
        "geminiConfigDir",
        "grokConfigDir",
        "hermesConfigDir",
        "openclawConfigDir",
        "opencodeConfigDir",
      ].sort(),
    );
    expect(CONFIG_DIR_FIELDS).toEqual(
      Object.values(DIRECTORY_KEY_TO_SETTINGS_FIELD),
    );
  });

  it("sanitizeDir trims and maps blank values to undefined", () => {
    expect(sanitizeDir("  /a  ")).toBe("/a");
    expect(sanitizeDir("   ")).toBeUndefined();
    expect(sanitizeDir("")).toBeUndefined();
    expect(sanitizeDir(null)).toBeUndefined();
    expect(sanitizeDir(undefined)).toBeUndefined();
  });

  it("sanitizeConfigDirs sanitizes every dir field and keeps other fields", () => {
    const input = {
      language: "en",
      claudeConfigDir: " /claude ",
      hermesConfigDir: "   ",
      openclawConfigDir: "/openclaw",
    };
    const result = sanitizeConfigDirs(input);

    expect(result).not.toBe(input);
    expect(result.language).toBe("en");
    expect(result.claudeConfigDir).toBe("/claude");
    expect(result.hermesConfigDir).toBeUndefined();
    expect(result.openclawConfigDir).toBe("/openclaw");
    // Input is not mutated.
    expect(input.hermesConfigDir).toBe("   ");
  });

  it("haveConfigDirsChanged compares sanitized values of every field", () => {
    expect(
      haveConfigDirsChanged(
        { hermesConfigDir: " /h " },
        { hermesConfigDir: "/h" },
      ),
    ).toBe(false);
    expect(
      haveConfigDirsChanged(
        { hermesConfigDir: "   " },
        { hermesConfigDir: "" },
      ),
    ).toBe(false);
    expect(
      haveConfigDirsChanged(
        { hermesConfigDir: "/new" },
        { hermesConfigDir: "/old" },
      ),
    ).toBe(true);
    expect(haveConfigDirsChanged({ grokConfigDir: "/g" }, undefined)).toBe(
      true,
    );
    expect(haveConfigDirsChanged({}, null)).toBe(false);
  });

  it("getDirectoryOverrides keys sanitized dirs by directory key", () => {
    expect(
      getDirectoryOverrides({
        claudeConfigDir: " /c ",
        grokConfigDir: "   ",
        hermesConfigDir: "/h",
      }),
    ).toEqual({
      claude: "/c",
      codex: undefined,
      gemini: undefined,
      grokbuild: undefined,
      opencode: undefined,
      openclaw: undefined,
      hermes: "/h",
    });
  });
});
