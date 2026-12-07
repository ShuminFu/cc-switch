import { describe, it, expect } from "vitest";
import type { TFunction } from "i18next";
import {
  formatSkillError,
  parseSkillError,
} from "@/lib/errors/skillErrorParser";

// 返回 key 与插值参数，便于断言错误码到 i18n key 的映射
const t = ((key: string, options?: Record<string, string>) =>
  options && Object.keys(options).length > 0
    ? `${key}|${JSON.stringify(options)}`
    : key) as unknown as TFunction;

// 与后端 format_skill_error("ARCHIVE_TOO_LARGE", ...) 的输出格式一致
const archiveTooLarge = JSON.stringify({
  code: "ARCHIVE_TOO_LARGE",
  context: { limit: "512 MB", maxEntries: "10000" },
  suggestion: "checkRepoUrl",
});

describe("skillErrorParser", () => {
  it("parses structured backend errors", () => {
    expect(parseSkillError(archiveTooLarge)).toEqual({
      code: "ARCHIVE_TOO_LARGE",
      context: { limit: "512 MB", maxEntries: "10000" },
      suggestion: "checkRepoUrl",
    });
    expect(parseSkillError("plain failure")).toBeNull();
  });

  it("maps ARCHIVE_TOO_LARGE to skills.error.archiveTooLarge with its limits", () => {
    const { title, description } = formatSkillError(archiveTooLarge, t);

    expect(title).toBe("skills.installFailed");
    const [message, suggestion] = description.split("\n\n");
    expect(message).toBe(
      `skills.error.archiveTooLarge|${JSON.stringify({
        limit: "512 MB",
        maxEntries: "10000",
      })}`,
    );
    expect(suggestion).toBe("skills.error.suggestion.checkRepoUrl");
  });

  it("maps APP_ENTRY_BACKUP_FAILED to skills.error.appEntryBackupFailed", () => {
    // 与后端 AppEntryBackupFailed 的 Display 输出格式一致
    const raw = JSON.stringify({
      code: "APP_ENTRY_BACKUP_FAILED",
      context: { path: "/home/u/.claude/skills/foo", error: "disk full" },
      suggestion: "checkPermission",
    });
    const [message, suggestion] = formatSkillError(raw, t).description.split(
      "\n\n",
    );
    expect(message).toBe(
      `skills.error.appEntryBackupFailed|${JSON.stringify({
        path: "/home/u/.claude/skills/foo",
        error: "disk full",
      })}`,
    );
    expect(suggestion).toBe("skills.error.suggestion.checkPermission");
  });

  it("falls back to unknownError for unmapped codes", () => {
    const raw = JSON.stringify({ code: "SOMETHING_NEW", context: {} });
    expect(formatSkillError(raw, t).description).toBe(
      "skills.error.unknownError",
    );
  });

  it("returns non-structured errors verbatim", () => {
    expect(formatSkillError("Invalid skill directory name", t)).toEqual({
      title: "skills.installFailed",
      description: "Invalid skill directory name",
    });
  });
});
