import { describe, expect, it } from "vitest";
import {
  effectiveResumeCommand,
  isValidResumeTemplate,
} from "@/components/sessions/utils";

const session = {
  providerId: "claude",
  sessionId: "abc-123",
  resumeCommand: "claude --resume abc-123",
};

describe("resume command templates (FEAT-04)", () => {
  it("substitutes {id} when a valid template exists", () => {
    expect(
      effectiveResumeCommand(session, {
        claude: "claude --resume {id} --verbose",
      }),
    ).toBe("claude --resume abc-123 --verbose");
  });

  it("falls back to the scanned command without a template", () => {
    expect(effectiveResumeCommand(session, {})).toBe("claude --resume abc-123");
    expect(effectiveResumeCommand(session, undefined)).toBe(
      "claude --resume abc-123",
    );
  });

  it("ignores templates with shell operators or no {id}", () => {
    expect(isValidResumeTemplate("claude --resume {id}; rm -rf ~")).toBe(false);
    expect(isValidResumeTemplate("claude --resume")).toBe(false);
    expect(
      effectiveResumeCommand(session, { claude: "claude {id} && evil" }),
    ).toBe("claude --resume abc-123");
  });
});
