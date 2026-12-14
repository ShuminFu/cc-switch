import { describe, expect, expectTypeOf, it } from "vitest";
import {
  APP_CONFIG_DIR_FIELDS,
  hasAppConfigDirChanged,
  sanitizeAppConfigDirs,
  type AppConfigDirField,
} from "@/hooks/appConfigDirFields";
import type { SettingsFormState } from "@/hooks/useSettingsForm";

type ConfigDirKeys = Extract<keyof SettingsFormState, `${string}ConfigDir`>;

describe("APP_CONFIG_DIR_FIELDS", () => {
  it("lists every SettingsFormState key ending in ConfigDir", () => {
    // Compile-time: the table and the type's *ConfigDir keys are identical.
    expectTypeOf<AppConfigDirField>().toEqualTypeOf<ConfigDirKeys>();

    const expected: Record<ConfigDirKeys, true> = {
      claudeConfigDir: true,
      codexConfigDir: true,
      geminiConfigDir: true,
      grokConfigDir: true,
      opencodeConfigDir: true,
      openclawConfigDir: true,
      hermesConfigDir: true,
    };
    expect([...APP_CONFIG_DIR_FIELDS].sort()).toEqual(
      Object.keys(expected).sort(),
    );
  });

  it("sanitizes whitespace-only values to undefined", () => {
    const dirs = sanitizeAppConfigDirs({
      hermesConfigDir: "   ",
      claudeConfigDir: " /c ",
    });
    expect(dirs.hermesConfigDir).toBeUndefined();
    expect(dirs.claudeConfigDir).toBe("/c");
    expect(Object.keys(dirs).sort()).toEqual([...APP_CONFIG_DIR_FIELDS].sort());
  });

  it("detects a change in any single field, including hermes", () => {
    expect(hasAppConfigDirChanged({ hermesConfigDir: "/h" }, {})).toBe(true);
    expect(
      hasAppConfigDirChanged(
        { hermesConfigDir: " /h " },
        { hermesConfigDir: "/h" },
      ),
    ).toBe(false);
    expect(hasAppConfigDirChanged({ hermesConfigDir: "  " }, null)).toBe(false);
  });
});
