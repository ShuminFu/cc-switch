import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SessionExportMenu } from "@/components/sessions/SessionExportMenu";
import { sessionsApi } from "@/lib/api/sessions";

const toastSuccess = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: vi.fn(),
  },
}));

const session = {
  providerId: "claude",
  sessionId: "abc",
  title: "Fix the parser",
  projectDir: "/work/app",
  sourcePath: "/home/u/.claude/projects/x/abc.jsonl",
};

describe("UX-12: session export menu", () => {
  afterEach(() => vi.restoreAllMocks());

  it("exports as HTML with masking on by default", async () => {
    const spy = vi
      .spyOn(sessionsApi, "export")
      .mockResolvedValue("/tmp/claude-Fix-the-parser.html");
    const user = userEvent.setup();
    render(<SessionExportMenu session={session} />);
    await user.click(
      screen.getByRole("button", { name: "sessionManager.export.title" }),
    );
    await user.click(await screen.findByText("sessionManager.export.html"));
    await waitFor(() => expect(spy).toHaveBeenCalled());
    expect(spy).toHaveBeenCalledWith(
      expect.objectContaining({
        providerId: "claude",
        sessionId: "abc",
        sourcePath: session.sourcePath,
        format: "html",
        mask: true,
      }),
    );
    await waitFor(() => expect(toastSuccess).toHaveBeenCalled());
  });

  it("can export without masking", async () => {
    const spy = vi.spyOn(sessionsApi, "export").mockResolvedValue(null);
    const user = userEvent.setup();
    render(<SessionExportMenu session={session} />);
    await user.click(
      screen.getByRole("button", { name: "sessionManager.export.title" }),
    );
    await user.click(await screen.findByText("sessionManager.export.mask"));
    await user.click(await screen.findByText("sessionManager.export.markdown"));
    await waitFor(() =>
      expect(spy).toHaveBeenCalledWith(
        expect.objectContaining({ format: "markdown", mask: false }),
      ),
    );
  });

  it("is disabled for sessions without a source file", () => {
    render(
      <SessionExportMenu session={{ ...session, sourcePath: undefined }} />,
    );
    expect(
      screen.getByRole("button", { name: "sessionManager.export.title" }),
    ).toBeDisabled();
  });
});
