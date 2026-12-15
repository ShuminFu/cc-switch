import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import WorkspaceFileEditor from "@/components/workspace/WorkspaceFileEditor";
import WorkspaceFilesPanel from "@/components/workspace/WorkspaceFilesPanel";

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

const readCalls: { filename: string; d: Deferred<string | null> }[] = [];
const readFile = vi.fn((filename: string) => {
  const d = deferred<string | null>();
  readCalls.push({ filename, d });
  return d.promise;
});
const writeFile = vi.fn(async (_filename: string, _content: string) => {});

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    readFile: (filename: string) => readFile(filename),
    writeFile: (filename: string, content: string) =>
      writeFile(filename, content),
    getFileStatus: vi.fn(async (filenames: string[]) =>
      filenames.map((filename) => ({
        filename,
        exists: false,
        sizeBytes: null,
        modifiedAt: null,
        error: null,
      })),
    ),
    openDirectory: vi.fn(async () => {}),
    listDailyMemoryFiles: vi.fn(async () => []),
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

const takeReads = () => readCalls.splice(0, readCalls.length);

const saveButton = () => screen.getByRole("button", { name: "common.save" });

describe("WorkspaceFileEditor (CCS-263)", () => {
  beforeEach(() => {
    readCalls.length = 0;
  });

  it("open A, close, open B, resolve A then B: shows only B's content", async () => {
    render(<WorkspaceFilesPanel />);

    // The panel's status dots come from metadata (CCS-291): no reads on mount.
    await act(async () => {});
    expect(takeReads()).toEqual([]);

    fireEvent.click(screen.getByText("AGENTS.md"));
    const [readA] = takeReads();
    expect(readA.filename).toBe("AGENTS.md");

    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    // Closing the editor refreshes that file's status without reading it.
    await act(async () => {});
    expect(takeReads()).toEqual([]);

    fireEvent.click(screen.getByText("SOUL.md"));
    const [readB] = takeReads();
    expect(readB.filename).toBe("SOUL.md");

    await act(async () => {
      readA.d.resolve("# agents text");
    });
    expect(screen.queryByLabelText("editor")).not.toBeInTheDocument();
    expect(saveButton()).toBeDisabled();

    await act(async () => {
      readB.d.resolve("# soul text");
    });
    expect(screen.getByLabelText("editor")).toHaveValue("# soul text");

    fireEvent.click(saveButton());
    await act(async () => {});
    expect(writeFile).toHaveBeenCalledTimes(1);
    expect(writeFile).toHaveBeenCalledWith("SOUL.md", "# soul text");
  });

  it("ignores a late read of the previous file after switching files", async () => {
    const { rerender } = render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={vi.fn()} />,
    );
    const [readA] = takeReads();

    rerender(
      <WorkspaceFileEditor filename="SOUL.md" isOpen onClose={vi.fn()} />,
    );
    const [readB] = takeReads();
    expect(readB.filename).toBe("SOUL.md");

    await act(async () => {
      readB.d.resolve("# soul text");
    });
    await act(async () => {
      readA.d.resolve("# agents text");
    });
    expect(screen.getByLabelText("editor")).toHaveValue("# soul text");
  });

  it("a late failure of the previous file does not affect the next one", async () => {
    const { toast } = await import("sonner");
    const { rerender } = render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={vi.fn()} />,
    );
    const [readA] = takeReads();

    rerender(
      <WorkspaceFileEditor filename="SOUL.md" isOpen onClose={vi.fn()} />,
    );
    const [readB] = takeReads();

    await act(async () => {
      readA.d.reject("permission denied");
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(toast.error).not.toHaveBeenCalled();

    await act(async () => {
      readB.d.resolve("# soul text");
    });
    expect(screen.getByLabelText("editor")).toHaveValue("# soul text");
    expect(saveButton()).toBeEnabled();
  });

  it("shows an error with Retry and blocks Save until a read succeeds", async () => {
    const { rerender } = render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={vi.fn()} />,
    );
    await act(async () => {
      takeReads()[0].d.resolve("# agents text");
    });
    expect(screen.getByLabelText("editor")).toHaveValue("# agents text");

    rerender(
      <WorkspaceFileEditor filename="SOUL.md" isOpen onClose={vi.fn()} />,
    );
    await act(async () => {
      takeReads()[0].d.reject("stream did not contain valid UTF-8");
    });

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("workspace.loadFailedHint");
    // Neither the old text nor an empty buffer is editable or savable.
    expect(screen.queryByLabelText("editor")).not.toBeInTheDocument();
    expect(saveButton()).toBeDisabled();
    fireEvent.click(saveButton());
    await act(async () => {});
    expect(writeFile).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "common.retry" }));
    const [retry] = takeReads();
    expect(retry.filename).toBe("SOUL.md");
    await act(async () => {
      retry.d.resolve("# soul text");
    });

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByLabelText("editor")).toHaveValue("# soul text");
    expect(saveButton()).toBeEnabled();
    fireEvent.click(saveButton());
    await act(async () => {});
    expect(writeFile).toHaveBeenCalledWith("SOUL.md", "# soul text");
  });
});

describe("WorkspaceFileEditor unsaved edits (CCS-286)", () => {
  beforeEach(() => {
    readCalls.length = 0;
    writeFile.mockClear();
  });

  const openFile = async (text: string) => {
    const onClose = vi.fn();
    render(
      <WorkspaceFileEditor filename="AGENTS.md" isOpen onClose={onClose} />,
    );
    await act(async () => {
      takeReads()[0].d.resolve(text);
    });
    return { onClose };
  };

  const back = () =>
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
  const confirmTitle = () => screen.queryByText("common.discardChangesTitle");

  it("closes at once when nothing was changed", async () => {
    const { onClose } = await openFile("# Agents");

    back();

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(confirmTitle()).not.toBeInTheDocument();
  });

  it("asks before Back or Escape discard unsaved edits", async () => {
    const { onClose } = await openFile("# Agents");
    fireEvent.change(screen.getByLabelText("editor"), {
      target: { value: "# Agents edited" },
    });

    back();
    expect(confirmTitle()).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.keepEditing" }));
    await waitFor(() => expect(confirmTitle()).not.toBeInTheDocument());
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByLabelText("editor")).toHaveValue("# Agents edited");

    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(confirmTitle()).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "common.discardChanges" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("closes at once after the edits were saved", async () => {
    const { onClose } = await openFile("# Agents");
    fireEvent.change(screen.getByLabelText("editor"), {
      target: { value: "# Agents edited" },
    });

    await act(async () => {
      fireEvent.click(saveButton());
    });
    expect(writeFile).toHaveBeenCalledWith("AGENTS.md", "# Agents edited");

    back();
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(confirmTitle()).not.toBeInTheDocument();
  });
});
