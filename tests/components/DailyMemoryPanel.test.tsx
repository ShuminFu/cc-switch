import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";
import type {
  DailyMemoryFileInfo,
  DailyMemorySearchResult,
} from "@/lib/api/workspace";

// framer-motion measures layout via window.scrollTo, which jsdom does not implement.
window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;

type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason: unknown) => void;
};

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const api = vi.hoisted(() => ({
  listDailyMemoryFiles: vi.fn(),
  readDailyMemoryFile: vi.fn(),
  writeDailyMemoryFile: vi.fn(),
  searchDailyMemoryFiles: vi.fn(),
  deleteDailyMemoryFile: vi.fn(),
}));

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    listDailyMemoryFiles: () => api.listDailyMemoryFiles(),
    readDailyMemoryFile: (filename: string) =>
      api.readDailyMemoryFile(filename),
    writeDailyMemoryFile: (filename: string, content: string) =>
      api.writeDailyMemoryFile(filename, content),
    searchDailyMemoryFiles: (query: string) =>
      api.searchDailyMemoryFiles(query),
    deleteDailyMemoryFile: (filename: string) =>
      api.deleteDailyMemoryFile(filename),
    openDirectory: vi.fn(async () => {}),
    getDirectories: vi.fn(async () => ({
      workspace: "/home/test/.openclaw/workspace",
      memory: "/home/test/.openclaw/workspace/memory",
    })),
  },
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/components/MarkdownEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange?: (value: string) => void;
  }) => (
    <textarea
      aria-label="editor"
      value={value}
      onChange={(event) => onChange?.(event.target.value)}
    />
  ),
}));

const fileInfo = (date: string): DailyMemoryFileInfo => ({
  filename: `${date}.md`,
  date,
  sizeBytes: 10,
  modifiedAt: 0,
  preview: "",
});

const searchHit = (date: string): DailyMemorySearchResult => ({
  filename: `${date}.md`,
  date,
  sizeBytes: 10,
  modifiedAt: 0,
  snippet: `snippet ${date}`,
  matchCount: 1,
});

const TODAY = "2026-12-15";
const todayButton = () =>
  screen.getByRole("button", { name: "workspace.dailyMemory.createToday" });
const saveButton = () => screen.getByRole("button", { name: "common.save" });

describe("DailyMemoryPanel (CCS-265)", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 15, 9, 30));
    api.listDailyMemoryFiles.mockReset();
    api.readDailyMemoryFile.mockReset();
    api.writeDailyMemoryFile.mockReset().mockResolvedValue(undefined);
    api.searchDailyMemoryFiles.mockReset();
    api.deleteDailyMemoryFile.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("Today opens today's note from disk even when the cached list misses it", async () => {
    // The list was loaded before OpenClaw wrote today's note.
    api.listDailyMemoryFiles.mockResolvedValue([]);
    api.readDailyMemoryFile.mockResolvedValue("# written by the agent");
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    await waitFor(() => expect(todayButton()).toBeEnabled());

    fireEvent.click(todayButton());

    expect(await screen.findByLabelText("editor")).toHaveValue(
      "# written by the agent",
    );
    expect(api.readDailyMemoryFile).toHaveBeenCalledWith(`${TODAY}.md`);

    fireEvent.click(saveButton());
    await waitFor(() =>
      expect(api.writeDailyMemoryFile).toHaveBeenCalledWith(
        `${TODAY}.md`,
        "# written by the agent",
      ),
    );
  });

  it("Today opens an empty buffer only when today's note does not exist", async () => {
    api.listDailyMemoryFiles.mockResolvedValue([]);
    api.readDailyMemoryFile.mockResolvedValue(null);
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    await waitFor(() => expect(todayButton()).toBeEnabled());

    fireEvent.click(todayButton());

    expect(await screen.findByLabelText("editor")).toHaveValue("");
    expect(api.writeDailyMemoryFile).not.toHaveBeenCalled();
  });

  it("disables Today while the list is loading", async () => {
    const list = deferred<DailyMemoryFileInfo[]>();
    api.listDailyMemoryFiles.mockReturnValue(list.promise);
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);

    expect(todayButton()).toBeDisabled();

    await act(async () => {
      list.resolve([]);
    });
    expect(todayButton()).toBeEnabled();
  });

  it("opening note A then quickly note B never shows A's content in B's editor", async () => {
    api.listDailyMemoryFiles.mockResolvedValue([
      fileInfo("2026-12-14"),
      fileInfo("2026-12-13"),
    ]);
    const readA = deferred<string | null>();
    const readB = deferred<string | null>();
    api.readDailyMemoryFile
      .mockReturnValueOnce(readA.promise)
      .mockReturnValueOnce(readB.promise);
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);

    fireEvent.click(await screen.findByText("2026-12-14"));
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    fireEvent.click(await screen.findByText("2026-12-13"));
    expect(api.readDailyMemoryFile).toHaveBeenLastCalledWith("2026-12-13.md");

    await act(async () => {
      readA.resolve("# note A");
    });
    expect(screen.queryByLabelText("editor")).not.toBeInTheDocument();
    expect(saveButton()).toBeDisabled();

    await act(async () => {
      readB.resolve("# note B");
    });
    expect(screen.getByLabelText("editor")).toHaveValue("# note B");
  });

  it("a late read failure of note A does not close note B's editor", async () => {
    api.listDailyMemoryFiles.mockResolvedValue([
      fileInfo("2026-12-14"),
      fileInfo("2026-12-13"),
    ]);
    const readA = deferred<string | null>();
    api.readDailyMemoryFile
      .mockReturnValueOnce(readA.promise)
      .mockResolvedValueOnce("# note B");
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);

    fireEvent.click(await screen.findByText("2026-12-14"));
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    fireEvent.click(await screen.findByText("2026-12-13"));
    expect(await screen.findByLabelText("editor")).toHaveValue("# note B");

    await act(async () => {
      readA.reject("permission denied");
    });
    expect(screen.getByLabelText("editor")).toHaveValue("# note B");
  });

  it("a late list load does not replace a newer list (CCS-265 follow-up)", async () => {
    const firstList = deferred<DailyMemoryFileInfo[]>();
    api.listDailyMemoryFiles
      .mockReturnValueOnce(firstList.promise)
      .mockResolvedValueOnce([fileInfo("2026-12-14")]);
    const onClose = vi.fn();
    const { rerender } = render(<DailyMemoryPanel isOpen onClose={onClose} />);

    // Closed and reopened while the first load is still running.
    rerender(<DailyMemoryPanel isOpen={false} onClose={onClose} />);
    rerender(<DailyMemoryPanel isOpen onClose={onClose} />);
    expect(await screen.findByText("2026-12-14")).toBeInTheDocument();

    await act(async () => {
      firstList.resolve([fileInfo("2026-12-01")]);
    });
    expect(screen.getByText("2026-12-14")).toBeInTheDocument();
    expect(screen.queryByText("2026-12-01")).not.toBeInTheDocument();
    expect(todayButton()).toBeEnabled();
  });

  describe("search", () => {
    beforeEach(() => {
      // Fake the 300 ms debounce too, so the tests advance the clock instead
      // of waiting for real time. (A second useFakeTimers call is a no-op
      // while the outer Date-only fake is installed.)
      vi.useRealTimers();
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
      vi.setSystemTime(new Date(2026, 11, 15, 9, 30));
    });

    /** Runs due timers and the promise callbacks they schedule. */
    const advance = (ms: number) =>
      act(async () => {
        await vi.advanceTimersByTimeAsync(ms);
      });

    const openSearchInput = async () => {
      render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
      await advance(0);
      expect(todayButton()).toBeEnabled();
      fireEvent.click(
        screen.getByTitle("workspace.dailyMemory.searchScopeHint"),
      );
      await advance(0);
      return screen.getByPlaceholderText(
        "workspace.dailyMemory.searchPlaceholder",
      );
    };

    const typeQuery = async (input: HTMLElement, value: string) => {
      fireEvent.change(input, { target: { value } });
      await advance(300);
    };

    it("shows only the latest query's results and keeps searching until it finishes", async () => {
      api.listDailyMemoryFiles.mockResolvedValue([]);
      const first = deferred<DailyMemorySearchResult[]>();
      const second = deferred<DailyMemorySearchResult[]>();
      api.searchDailyMemoryFiles
        .mockReturnValueOnce(first.promise)
        .mockReturnValueOnce(second.promise);
      const input = await openSearchInput();

      await typeQuery(input, "alpha");
      expect(api.searchDailyMemoryFiles).toHaveBeenCalledWith("alpha");
      await typeQuery(input, "beta");
      expect(api.searchDailyMemoryFiles).toHaveBeenCalledWith("beta");

      // The older query finishes first: its results are dropped and the
      // spinner keeps running for the newer one.
      await act(async () => {
        first.resolve([searchHit("2026-12-01")]);
      });
      expect(screen.getByText("workspace.dailyMemory.searching")).toBeVisible();
      expect(screen.queryByText("2026-12-01")).not.toBeInTheDocument();

      await act(async () => {
        second.resolve([searchHit("2026-12-02")]);
      });
      expect(screen.getByText("2026-12-02")).toBeInTheDocument();
      expect(screen.queryByText("2026-12-01")).not.toBeInTheDocument();
      expect(
        screen.queryByText("workspace.dailyMemory.searching"),
      ).not.toBeInTheDocument();
    });

    it("drops an older query's results that arrive after the latest one", async () => {
      api.listDailyMemoryFiles.mockResolvedValue([]);
      const first = deferred<DailyMemorySearchResult[]>();
      api.searchDailyMemoryFiles
        .mockReturnValueOnce(first.promise)
        .mockResolvedValueOnce([searchHit("2026-12-02")]);
      const input = await openSearchInput();

      await typeQuery(input, "alpha");
      expect(api.searchDailyMemoryFiles).toHaveBeenCalledWith("alpha");
      await typeQuery(input, "beta");
      expect(screen.getByText("2026-12-02")).toBeInTheDocument();

      await act(async () => {
        first.resolve([searchHit("2026-12-01")]);
      });
      expect(screen.getByText("2026-12-02")).toBeInTheDocument();
      expect(screen.queryByText("2026-12-01")).not.toBeInTheDocument();
    });
  });
});

describe("DailyMemoryPanel delete confirm (CCS-278)", () => {
  const confirmTitle = "workspace.dailyMemory.confirmDeleteTitle";

  beforeEach(() => {
    api.listDailyMemoryFiles
      .mockReset()
      .mockResolvedValue([fileInfo("2026-12-14")]);
    api.deleteDailyMemoryFile.mockReset();
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  const openDeleteConfirm = async () => {
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    const row = (await screen.findByText("2026-12-14")).closest("button")!;
    fireEvent.click(row.querySelector(".lucide-trash-2")!);
    const dialog = screen.getByRole("dialog", { name: confirmTitle });
    return {
      dialog,
      confirm: within(dialog).getByRole("button", { name: "common.confirm" }),
    };
  };

  it("deletes once on a double click and closes on success", async () => {
    const request = deferred<void>();
    api.deleteDailyMemoryFile.mockReturnValue(request.promise);
    const { confirm } = await openDeleteConfirm();

    fireEvent.click(confirm);
    fireEvent.click(confirm);

    expect(api.deleteDailyMemoryFile).toHaveBeenCalledTimes(1);
    expect(api.deleteDailyMemoryFile).toHaveBeenCalledWith("2026-12-14.md");
    expect(confirm).toBeDisabled();

    api.listDailyMemoryFiles.mockResolvedValue([]);
    await act(async () => {
      request.resolve();
    });
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: confirmTitle }),
      ).not.toBeInTheDocument(),
    );
    expect(toast.success).toHaveBeenCalledWith(
      "workspace.dailyMemory.deleteSuccess",
    );
  });

  it("keeps the dialog open with the button enabled when the delete fails", async () => {
    api.deleteDailyMemoryFile.mockRejectedValue(new Error("file locked"));
    const { dialog, confirm } = await openDeleteConfirm();

    fireEvent.click(confirm);

    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "workspace.dailyMemory.deleteFailed",
      ),
    );
    expect(dialog).toBeInTheDocument();
    expect(confirm).toBeEnabled();
  });
});

describe("DailyMemoryPanel unsaved edits (CCS-286)", () => {
  beforeEach(() => {
    api.listDailyMemoryFiles
      .mockReset()
      .mockResolvedValue([fileInfo("2026-12-14")]);
    api.readDailyMemoryFile.mockReset().mockResolvedValue("# notes");
    api.writeDailyMemoryFile.mockReset().mockResolvedValue(undefined);
  });

  const openNote = async () => {
    const onClose = vi.fn();
    render(<DailyMemoryPanel isOpen onClose={onClose} />);
    fireEvent.click(await screen.findByText("2026-12-14"));
    expect(await screen.findByLabelText("editor")).toHaveValue("# notes");
    return { onClose };
  };

  const back = () =>
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
  const confirmTitle = () => screen.queryByText("common.discardChangesTitle");

  it("returns to the list at once when the note is unchanged", async () => {
    await openNote();

    back();

    expect(confirmTitle()).not.toBeInTheDocument();
    expect(screen.queryByLabelText("editor")).not.toBeInTheDocument();
    expect(
      await screen.findByText("workspace.dailyMemory.title"),
    ).toBeInTheDocument();
  });

  it("asks before leaving the editor with unsaved edits", async () => {
    const { onClose } = await openNote();
    fireEvent.change(screen.getByLabelText("editor"), {
      target: { value: "# notes, edited" },
    });

    back();
    expect(confirmTitle()).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.keepEditing" }));
    await waitFor(() => expect(confirmTitle()).not.toBeInTheDocument());
    expect(screen.getByLabelText("editor")).toHaveValue("# notes, edited");

    back();
    fireEvent.click(
      screen.getByRole("button", { name: "common.discardChanges" }),
    );
    await waitFor(() =>
      expect(screen.queryByLabelText("editor")).not.toBeInTheDocument(),
    );
    expect(onClose).not.toHaveBeenCalled();
  });

  it("returns at once after the edits were saved", async () => {
    await openNote();
    fireEvent.change(screen.getByLabelText("editor"), {
      target: { value: "# notes, edited" },
    });
    fireEvent.click(saveButton());
    await waitFor(() =>
      expect(api.writeDailyMemoryFile).toHaveBeenCalledWith(
        "2026-12-14.md",
        "# notes, edited",
      ),
    );
    await waitFor(() => expect(saveButton()).toBeEnabled());

    back();

    expect(confirmTitle()).not.toBeInTheDocument();
    expect(screen.queryByLabelText("editor")).not.toBeInTheDocument();
  });
});
