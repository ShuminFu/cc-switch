import i18next from "i18next";
import { beforeAll, describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";
import type { AppId } from "@/lib/api/types";
import { getAppLabel } from "@/utils/appLabel";

// Every AppId; the Record type makes the compiler flag a newly added one.
const APP_IDS = Object.keys({
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
} satisfies Record<AppId, true>) as AppId[];

describe("getAppLabel", () => {
  // The global test i18n has empty resources, so use a dedicated instance.
  const i18n = i18next.createInstance();
  const t = (key: string) => i18n.t(key);

  beforeAll(async () => {
    await i18n.init({
      lng: "en",
      resources: { en: { translation: en } },
      interpolation: { escapeValue: false },
    });
  });

  it.each(APP_IDS)("returns the en apps.* label for %s", (appId) => {
    expect(getAppLabel(appId, t)).toBe(
      (en.apps as Record<string, string>)[appId],
    );
  });

  it("labels grokbuild as Grok Build", () => {
    expect(getAppLabel("grokbuild", t)).toBe("Grok Build");
  });

  it("falls back to the raw id for an unknown app", () => {
    expect(getAppLabel("unknown-app", t)).toBe("unknown-app");
  });
});
