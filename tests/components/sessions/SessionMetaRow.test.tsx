import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { SessionMetaRow } from "@/components/sessions/SessionMetaRow";

const renderRow = (
  session: Parameters<typeof SessionMetaRow>[0]["session"],
) => {
  const onCopy = vi.fn();
  render(
    <TooltipProvider>
      <SessionMetaRow session={session} onCopy={onCopy} />
    </TooltipProvider>,
  );
  return onCopy;
};

describe("SessionMetaRow (REF-22)", () => {
  it("shows base names and copies full paths with the right message", () => {
    const onCopy = renderRow({
      lastActiveAt: 1_700_000_000_000,
      createdAt: 1,
      projectDir: "/home/u/projects/app",
      sourcePath: "/home/u/.codex/sessions/s1.jsonl",
    });
    fireEvent.click(screen.getByRole("button", { name: /app/ }));
    expect(onCopy).toHaveBeenCalledWith(
      "/home/u/projects/app",
      "sessionManager.projectDirCopied",
    );
    fireEvent.click(screen.getByRole("button", { name: /s1\.jsonl/ }));
    expect(onCopy).toHaveBeenCalledWith(
      "/home/u/.codex/sessions/s1.jsonl",
      "sessionManager.sourcePathCopied",
    );
  });

  it("omits path buttons that the session does not have", () => {
    renderRow({
      lastActiveAt: null,
      createdAt: 1,
      projectDir: null,
      sourcePath: "/s/x.jsonl",
    });
    expect(screen.getAllByRole("button")).toHaveLength(1);
  });
});
