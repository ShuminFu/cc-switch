import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import WorkspaceFilesPanel from "@/components/workspace/WorkspaceFilesPanel";
import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";
import { server } from "../msw/server";
import { TAURI_ENDPOINT, mockInvokeError } from "../msw/unhandledInvokes";

// framer-motion measures layout via window.scrollTo, which jsdom does not implement.
window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

// What get_openclaw_workspace_dir resolves for an overridden OpenClaw directory.
const CUSTOM_WORKSPACE_DIR = "/srv/custom-openclaw/workspace";
const CUSTOM_MEMORY_DIR = "/srv/custom-openclaw/workspace/memory";

let openedSubdirs: string[] = [];

const useWorkspaceHandlers = () => {
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_openclaw_workspace_dir`, () =>
      HttpResponse.json({
        workspace: CUSTOM_WORKSPACE_DIR,
        memory: CUSTOM_MEMORY_DIR,
      }),
    ),
    http.post(
      `${TAURI_ENDPOINT}/workspace_file_status`,
      async ({ request }) => {
        const { filenames } = (await request.json()) as {
          filenames: string[];
        };
        return HttpResponse.json(
          filenames.map((filename) => ({
            filename,
            exists: false,
            sizeBytes: null,
            modifiedAt: null,
            error: null,
          })),
        );
      },
    ),
    http.post(`${TAURI_ENDPOINT}/list_daily_memory_files`, () =>
      HttpResponse.json([]),
    ),
    http.post(
      `${TAURI_ENDPOINT}/open_workspace_directory`,
      async ({ request }) => {
        const { subdir } = (await request.json()) as { subdir: string };
        openedSubdirs.push(subdir);
        return HttpResponse.json(true);
      },
    ),
  );
};

describe("OpenClaw workspace directory button (CCS-274)", () => {
  beforeEach(() => {
    openedSubdirs = [];
    vi.mocked(toast.error).mockReset();
    useWorkspaceHandlers();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("shows the overridden OpenClaw directory in the workspace panel", async () => {
    render(<WorkspaceFilesPanel />);

    expect(
      await screen.findByRole("button", {
        name: CUSTOM_WORKSPACE_DIR,
      }),
    ).toBeInTheDocument();
    expect(screen.queryByText(/~\/\.openclaw/)).not.toBeInTheDocument();
  });

  it("shows the overridden OpenClaw directory in the daily memory panel", async () => {
    render(<DailyMemoryPanel isOpen onClose={() => {}} />);

    expect(
      await screen.findByRole("button", {
        name: CUSTOM_MEMORY_DIR,
      }),
    ).toBeInTheDocument();
    expect(screen.queryByText(/~\/\.openclaw/)).not.toBeInTheDocument();
  });

  it("opens the folder from the keyboard with Enter and Space", async () => {
    const user = userEvent.setup();
    render(<WorkspaceFilesPanel />);

    const button = await screen.findByRole("button", {
      name: CUSTOM_WORKSPACE_DIR,
    });
    button.focus();
    expect(button).toHaveFocus();

    await user.keyboard("{Enter}");
    await waitFor(() => expect(openedSubdirs).toEqual(["workspace"]));

    await user.keyboard(" ");
    await waitFor(() =>
      expect(openedSubdirs).toEqual(["workspace", "workspace"]),
    );
  });

  it("shows an error toast and leaves no unhandled rejection when opening fails", async () => {
    mockInvokeError("open_workspace_directory", "permission denied");
    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown) => unhandled.push(reason);
    process.on("unhandledRejection", onUnhandled);

    try {
      const user = userEvent.setup();
      render(<DailyMemoryPanel isOpen onClose={() => {}} />);

      await user.click(
        await screen.findByRole("button", {
          name: CUSTOM_MEMORY_DIR,
        }),
      );

      await waitFor(() =>
        expect(toast.error).toHaveBeenCalledWith(
          "workspace.openDirectoryFailed",
          expect.objectContaining({ description: "permission denied" }),
        ),
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(unhandled).toEqual([]);
    } finally {
      process.off("unhandledRejection", onUnhandled);
    }
  });
});
