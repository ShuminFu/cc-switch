import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import WorkspaceFilesPanel from "@/components/workspace/WorkspaceFilesPanel";

const readFileMock = vi.fn();

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    getDirectories: () =>
      Promise.resolve({
        workspace: "/data/team-ws",
        memory: "/data/team-ws/memory",
      }),
    readFile: (filename: string) => readFileMock(filename),
    openDirectory: vi.fn(),
    listDailyMemoryFiles: () => Promise.resolve([]),
    searchDailyMemoryFiles: () => Promise.resolve([]),
  },
}));

describe("WorkspaceFilesPanel (CCS-232)", () => {
  it("shows the workspace directory resolved from openclaw.json", async () => {
    readFileMock.mockImplementation((filename: string) =>
      Promise.resolve(filename === "AGENTS.md" ? "agents" : null),
    );

    render(<WorkspaceFilesPanel />);

    expect(await screen.findByText("/data/team-ws")).toBeInTheDocument();
    expect(screen.queryByText(/~\/\.openclaw\/workspace/)).toBeNull();
    await waitFor(() => expect(readFileMock).toHaveBeenCalledWith("AGENTS.md"));
  });
});
