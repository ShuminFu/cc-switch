import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import WorkspaceFilesPanel from "@/components/workspace/WorkspaceFilesPanel";
import type { WorkspaceFileStatus } from "@/lib/api/workspace";

const readFileMock = vi.fn();
const getFileStatusMock = vi.fn();

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    getDirectories: () =>
      Promise.resolve({
        workspace: "/data/team-ws",
        memory: "/data/team-ws/memory",
      }),
    readFile: (filename: string) => readFileMock(filename),
    getFileStatus: (filenames: string[]) => getFileStatusMock(filenames),
    openDirectory: vi.fn(),
    listDailyMemoryFiles: () => Promise.resolve([]),
    searchDailyMemoryFiles: () => Promise.resolve([]),
  },
}));

vi.mock("@/components/workspace/WorkspaceFileEditor", () => ({
  default: ({
    filename,
    isOpen,
    onClose,
  }: {
    filename: string;
    isOpen: boolean;
    onClose: () => void;
  }) => (isOpen ? <button onClick={onClose}>close {filename}</button> : null),
}));

const ALL_FILES = [
  "AGENTS.md",
  "SOUL.md",
  "USER.md",
  "IDENTITY.md",
  "TOOLS.md",
  "MEMORY.md",
  "HEARTBEAT.md",
  "BOOTSTRAP.md",
  "BOOT.md",
];

const status = (
  filename: string,
  overrides: Partial<WorkspaceFileStatus> = {},
): WorkspaceFileStatus => ({
  filename,
  exists: false,
  sizeBytes: null,
  modifiedAt: null,
  error: null,
  ...overrides,
});

/** The status icon on a file's card, found by its accessible label. */
const statusOf = (filename: string, label: string) =>
  within(screen.getByRole("button", { name: new RegExp(filename) })).getByRole(
    "img",
    { name: label },
  );

describe("WorkspaceFilesPanel (CCS-232)", () => {
  it("shows the workspace directory resolved from openclaw.json", async () => {
    getFileStatusMock.mockImplementation((filenames: string[]) =>
      Promise.resolve(filenames.map((filename) => status(filename))),
    );

    render(<WorkspaceFilesPanel />);

    expect(await screen.findByText("/data/team-ws")).toBeInTheDocument();
    expect(screen.queryByText(/~\/\.openclaw\/workspace/)).toBeNull();
  });
});

describe("WorkspaceFilesPanel file status (CCS-291)", () => {
  it("checks every file with one metadata call and refreshes only the edited file", async () => {
    let soulCreated = false;
    getFileStatusMock.mockImplementation((filenames: string[]) =>
      Promise.resolve(
        filenames.map((filename) => {
          if (filename === "AGENTS.md") {
            return status(filename, {
              exists: true,
              sizeBytes: 6,
              modifiedAt: 1,
            });
          }
          if (filename === "MEMORY.md") {
            return status(filename, {
              exists: true,
              error: "Permission denied (os error 13)",
            });
          }
          if (filename === "SOUL.md" && soulCreated) {
            return status(filename, { exists: true, sizeBytes: 4 });
          }
          return status(filename);
        }),
      ),
    );

    render(<WorkspaceFilesPanel />);

    expect(
      await screen.findAllByRole("img", {
        name: "workspace.fileStatus.exists",
      }),
    ).toHaveLength(1);
    expect(getFileStatusMock).toHaveBeenCalledTimes(1);
    expect(getFileStatusMock).toHaveBeenCalledWith(ALL_FILES);
    expect(readFileMock).not.toHaveBeenCalled();

    statusOf("AGENTS.md", "workspace.fileStatus.exists");
    statusOf("SOUL.md", "workspace.fileStatus.missing");
    // A file that exists but can't be read is not shown as missing.
    statusOf("MEMORY.md", "workspace.fileStatus.unreadable");

    fireEvent.click(screen.getByRole("button", { name: /SOUL\.md/ }));
    soulCreated = true;
    fireEvent.click(screen.getByRole("button", { name: "close SOUL.md" }));

    await waitFor(() => statusOf("SOUL.md", "workspace.fileStatus.exists"));
    expect(getFileStatusMock).toHaveBeenCalledTimes(2);
    expect(getFileStatusMock).toHaveBeenLastCalledWith(["SOUL.md"]);
    statusOf("AGENTS.md", "workspace.fileStatus.exists");
    statusOf("MEMORY.md", "workspace.fileStatus.unreadable");
    expect(readFileMock).not.toHaveBeenCalled();
  });

  it("shows files as unreadable, not missing, when the status check fails", async () => {
    getFileStatusMock.mockRejectedValue("Failed to parse openclaw.json");

    render(<WorkspaceFilesPanel />);

    expect(
      await screen.findAllByRole("img", {
        name: "workspace.fileStatus.unreadable",
      }),
    ).toHaveLength(ALL_FILES.length);
    expect(
      screen.queryByRole("img", { name: "workspace.fileStatus.missing" }),
    ).toBeNull();
  });
});
