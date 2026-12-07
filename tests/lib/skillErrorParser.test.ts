import fs from "node:fs";
import path from "node:path";
import type { TFunction } from "i18next";
import { describe, expect, it } from "vitest";
import {
  formatSkillError,
  getErrorI18nKey,
  parseSkillError,
} from "@/lib/errors/skillErrorParser";

const REPO_ROOT = path.resolve(__dirname, "..", "..");

const t = ((key: string, ctx?: Record<string, unknown>) =>
  `${key}|${JSON.stringify(ctx ?? {})}`) as unknown as TFunction;

const skillError = (
  code: string,
  context: Record<string, string>,
  suggestion?: string,
) => JSON.stringify({ code, context, suggestion });

const lookup = (messages: unknown, key: string): unknown =>
  key
    .split(".")
    .reduce<unknown>(
      (node, segment) =>
        node && typeof node === "object"
          ? (node as Record<string, unknown>)[segment]
          : undefined,
      messages,
    );

describe("parseSkillError", () => {
  it("parses structured backend errors", () => {
    expect(
      parseSkillError(skillError("EMPTY_ARCHIVE", {}, "checkZipContent")),
    ).toEqual({
      code: "EMPTY_ARCHIVE",
      context: {},
      suggestion: "checkZipContent",
    });
  });

  it("returns null for plain error strings", () => {
    expect(parseSkillError("Skill not found: foo")).toBeNull();
  });
});

describe("formatSkillError", () => {
  it("translates the code with its context and appends the suggestion", () => {
    const { title, description } = formatSkillError(
      skillError(
        "DOWNLOAD_TIMEOUT",
        { owner: "acme", name: "skills", timeout: "60" },
        "checkNetwork",
      ),
      t,
      "skills.updateFailed",
    );

    expect(title).toBe("skills.updateFailed|{}");
    expect(description).toBe(
      'skills.error.downloadTimeout|{"owner":"acme","name":"skills","timeout":"60"}' +
        "\n\nskills.error.suggestion.checkNetwork|{}",
    );
  });

  it("renders the directory for INVALID_SKILL_DIRECTORY from repo installs", () => {
    const { description } = formatSkillError(
      skillError(
        "INVALID_SKILL_DIRECTORY",
        { directory: "../escape" },
        "checkZipContent",
      ),
      t,
    );

    expect(description.startsWith("skills.error.invalidSkillDirectory|")).toBe(
      true,
    );
    expect(description).toContain('"directory":"../escape"');
  });

  it("renders the ZIP path for INVALID_SKILL_DIRECTORY from ZIP installs", () => {
    const { description } = formatSkillError(
      skillError(
        "INVALID_SKILL_DIRECTORY",
        { zip: "/tmp/broken.zip" },
        "checkZipContent",
      ),
      t,
    );

    expect(description.startsWith("skills.error.invalidSkillInZip|")).toBe(
      true,
    );
    expect(description).toContain('"zip":"/tmp/broken.zip"');
  });

  it("renders the size limit for ARCHIVE_TOO_LARGE", () => {
    const { description } = formatSkillError(
      skillError("ARCHIVE_TOO_LARGE", { limitMb: "256" }),
      t,
    );

    expect(description).toBe('skills.error.archiveTooLarge|{"limitMb":"256"}');
  });

  it("renders the entry limit for ARCHIVE_TOO_MANY_ENTRIES", () => {
    const { description } = formatSkillError(
      skillError("ARCHIVE_TOO_MANY_ENTRIES", { limit: "50000" }),
      t,
    );

    expect(description).toBe(
      'skills.error.archiveTooManyEntries|{"limit":"50000"}',
    );
  });

  it("interpolates the archive limits in every locale", () => {
    for (const locale of ["en", "zh", "zh-TW", "ja"]) {
      const messages = JSON.parse(
        fs.readFileSync(
          path.join(REPO_ROOT, "src", "i18n", "locales", `${locale}.json`),
          "utf8",
        ),
      ) as unknown;
      expect(lookup(messages, "skills.error.archiveTooLarge")).toContain(
        "{{limitMb}}",
      );
      expect(lookup(messages, "skills.error.archiveTooManyEntries")).toContain(
        "{{limit}}",
      );
    }
  });

  it("passes non-JSON errors through unchanged", () => {
    expect(formatSkillError("disk full", t, "skills.installFailed")).toEqual({
      title: "skills.installFailed|{}",
      description: "disk full",
    });
  });
});

describe("getErrorI18nKey", () => {
  it("falls back to the unknown error key for unmapped codes", () => {
    expect(getErrorI18nKey("SOMETHING_NEW")).toBe("skills.error.unknownError");
  });

  it("selects the INVALID_SKILL_DIRECTORY key from the context shape", () => {
    expect(getErrorI18nKey("INVALID_SKILL_DIRECTORY", { directory: "x" })).toBe(
      "skills.error.invalidSkillDirectory",
    );
    expect(getErrorI18nKey("INVALID_SKILL_DIRECTORY", { zip: "a.zip" })).toBe(
      "skills.error.invalidSkillInZip",
    );
    expect(getErrorI18nKey("INVALID_SKILL_DIRECTORY")).toBe(
      "skills.error.invalidSkillDirectory",
    );
  });
});

describe("backend skill error codes", () => {
  const backendSources = [
    "src-tauri/src/services/skill.rs",
    "src-tauri/src/commands/skill.rs",
  ];
  const codes = new Set<string>();
  for (const file of backendSources) {
    const source = fs.readFileSync(path.join(REPO_ROOT, file), "utf8");
    for (const match of source.matchAll(
      /format_skill_error\(\s*"([A-Z_]+)"/g,
    )) {
      codes.add(match[1]);
    }
  }

  const locales = ["en", "zh", "zh-TW", "ja"].map((locale) => ({
    locale,
    messages: JSON.parse(
      fs.readFileSync(
        path.join(REPO_ROOT, "src", "i18n", "locales", `${locale}.json`),
        "utf8",
      ),
    ) as unknown,
  }));

  it("finds the error codes emitted by the backend", () => {
    expect(codes.size).toBeGreaterThan(0);
    expect(codes).toContain("INVALID_SKILL_DIRECTORY");
  });

  it.each([...codes])("maps %s to a dedicated message", (code) => {
    expect(getErrorI18nKey(code)).not.toBe("skills.error.unknownError");
  });

  it.each([...codes])("has a translation for %s in every locale", (code) => {
    const keys =
      code === "INVALID_SKILL_DIRECTORY"
        ? [
            getErrorI18nKey(code, { directory: "x" }),
            getErrorI18nKey(code, { zip: "x.zip" }),
          ]
        : [getErrorI18nKey(code)];

    for (const { locale, messages } of locales) {
      for (const key of keys) {
        expect(
          typeof lookup(messages, key),
          `${locale} is missing ${key}`,
        ).toBe("string");
      }
    }
  });
});
