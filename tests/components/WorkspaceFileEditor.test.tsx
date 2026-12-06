import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import WorkspaceFileEditor from "@/components/workspace/WorkspaceFileEditor";
import { workspaceApi } from "@/lib/api/workspace";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    readFile: vi.fn(),
    writeFile: vi.fn(),
  },
}));

vi.mock("@/components/MarkdownEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      data-testid="editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

const readFileMock = vi.mocked(workspaceApi.readFile);
const writeFileMock = vi.mocked(workspaceApi.writeFile);

const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};

const renderEditor = (filename: string, isOpen = true) =>
  render(
    <WorkspaceFileEditor
      filename={filename}
      isOpen={isOpen}
      onClose={() => {}}
    />,
  );

const saveButton = () => screen.getByRole("button", { name: "common.save" });

describe("WorkspaceFileEditor", () => {
  beforeEach(() => {
    readFileMock.mockReset();
    writeFileMock.mockReset();
    writeFileMock.mockResolvedValue(undefined);
  });

  it("blocks saving when the file cannot be read", async () => {
    readFileMock.mockRejectedValue(new Error("invalid utf-8"));

    renderEditor("A.md");

    expect(await screen.findByText("workspace.loadFailed")).toBeInTheDocument();
    expect(screen.getByText("invalid utf-8")).toBeInTheDocument();
    expect(screen.queryByTestId("editor")).toBeNull();
    expect(saveButton()).toBeDisabled();
    expect(toastErrorMock).toHaveBeenCalledWith("workspace.loadFailed");

    fireEvent.click(saveButton());
    expect(writeFileMock).not.toHaveBeenCalled();
  });

  it("does not carry the previous file's content into a file that fails to load", async () => {
    readFileMock.mockResolvedValueOnce("A-content");
    const { rerender } = renderEditor("A.md");

    expect(await screen.findByTestId("editor")).toHaveValue("A-content");

    readFileMock.mockRejectedValueOnce(new Error("permission denied"));
    rerender(
      <WorkspaceFileEditor filename="B.md" isOpen={true} onClose={() => {}} />,
    );

    expect(await screen.findByText("workspace.loadFailed")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("A-content")).toBeNull();
    expect(saveButton()).toBeDisabled();

    fireEvent.click(saveButton());
    expect(writeFileMock).not.toHaveBeenCalled();
  });

  it("ignores a stale response when another file was opened meanwhile", async () => {
    const readA = deferred<string | null>();
    const readB = deferred<string | null>();
    readFileMock.mockImplementation((filename: string) =>
      filename === "A.md" ? readA.promise : readB.promise,
    );

    const { rerender } = renderEditor("A.md");
    rerender(
      <WorkspaceFileEditor filename="B.md" isOpen={true} onClose={() => {}} />,
    );

    await act(async () => {
      readB.resolve("B-content");
    });
    expect(await screen.findByTestId("editor")).toHaveValue("B-content");

    await act(async () => {
      readA.resolve("A-content");
    });
    expect(screen.getByTestId("editor")).toHaveValue("B-content");
    expect(saveButton()).toBeEnabled();
  });

  it("clears a previous load error when the file is reopened successfully", async () => {
    readFileMock.mockRejectedValueOnce(new Error("busy"));
    const { rerender } = renderEditor("A.md");

    expect(await screen.findByText("workspace.loadFailed")).toBeInTheDocument();

    rerender(
      <WorkspaceFileEditor filename="" isOpen={false} onClose={() => {}} />,
    );
    readFileMock.mockResolvedValueOnce("recovered");
    rerender(
      <WorkspaceFileEditor filename="A.md" isOpen={true} onClose={() => {}} />,
    );

    expect(await screen.findByTestId("editor")).toHaveValue("recovered");
    expect(screen.queryByText("workspace.loadFailed")).toBeNull();
    expect(saveButton()).toBeEnabled();
  });

  it("saves edited content for a successfully loaded file", async () => {
    readFileMock.mockResolvedValue("x");

    renderEditor("A.md");

    const editor = await screen.findByTestId("editor");
    expect(editor).toHaveValue("x");

    fireEvent.change(editor, { target: { value: "y" } });
    fireEvent.click(saveButton());

    await waitFor(() =>
      expect(writeFileMock).toHaveBeenCalledWith("A.md", "y"),
    );
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith("workspace.saveSuccess"),
    );
  });

  it("treats a missing file as empty content", async () => {
    readFileMock.mockResolvedValue(null);

    renderEditor("NEW.md");

    expect(await screen.findByTestId("editor")).toHaveValue("");
    expect(saveButton()).toBeEnabled();
  });
});
