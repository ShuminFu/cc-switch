import {
  render,
  screen,
  fireEvent,
  waitFor,
  act,
} from "@testing-library/react";
import McpFormModal from "@/components/mcp/McpFormModal";
import { EditorView } from "codemirror";

const toastErrorMock = vi.hoisted(() => vi.fn());
const toastSuccessMock = vi.hoisted(() => vi.fn());
const upsertMock = vi.hoisted(() => {
  const fn = vi.fn();
  fn.mockResolvedValue(undefined);
  return fn;
});

vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
    success: (...args: unknown[]) => toastSuccessMock(...args),
  },
}));

// A stable t (like react-i18next's) so the editor is not rebuilt on every
// render, which would hide a stale onChange closure.
const stableT = vi.hoisted(
  () => (key: string, params?: Record<string, unknown>) =>
    params ? `${key}:${JSON.stringify(params)}` : key,
);

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: stableT,
  }),
  // 提供 initReactI18next 以兼容 i18n 初始化路径
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

vi.mock("@/config/mcpPresets", () => ({
  mcpPresets: [
    {
      id: "preset-stdio",
      server: { type: "stdio", command: "preset-cmd" },
    },
  ],
  getMcpPresetWithDescription: (preset: any) => ({
    ...preset,
    description: "Preset description",
    tags: ["preset"],
  }),
}));

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, onClick, type = "button", ...rest }: any) => (
    <button type={type} onClick={onClick} {...rest}>
      {children}
    </button>
  ),
}));

vi.mock("@/components/ui/input", () => ({
  Input: ({ value, onChange, ...rest }: any) => (
    <input
      value={value}
      onChange={(event) =>
        onChange?.({ target: { value: event.target.value } })
      }
      {...rest}
    />
  ),
}));

vi.mock("@/components/ui/textarea", () => ({
  Textarea: ({ value, onChange, ...rest }: any) => (
    <textarea
      value={value}
      onChange={(event) =>
        onChange?.({ target: { value: event.target.value } })
      }
      {...rest}
    />
  ),
}));

vi.mock("@/components/ui/checkbox", () => ({
  Checkbox: ({ id, checked, onCheckedChange, ...rest }: any) => (
    <input
      type="checkbox"
      id={id}
      checked={checked ?? false}
      onChange={(e) => onCheckedChange?.(e.target.checked)}
      {...rest}
    />
  ),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ children }: any) => <div>{children}</div>,
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
}));

vi.mock("@/components/mcp/McpWizardModal", () => ({
  default: ({ isOpen, onApply }: any) =>
    isOpen ? (
      <button
        type="button"
        data-testid="wizard-apply"
        onClick={() =>
          onApply(
            "wizard-id",
            JSON.stringify({ type: "stdio", command: "wizard-cmd" }),
          )
        }
      >
        wizard-apply
      </button>
    ) : null,
}));

vi.mock("@/hooks/useMcp", async () => {
  const actual =
    await vi.importActual<typeof import("@/hooks/useMcp")>("@/hooks/useMcp");
  return {
    ...actual,
    useUpsertMcpServer: () => ({
      mutateAsync: (...args: unknown[]) => upsertMock(...args),
    }),
  };
});

// jsdom lacks Range layout APIs that CodeMirror's measure pass uses.
if (!Range.prototype.getClientRects) {
  Range.prototype.getClientRects = () =>
    ({
      length: 0,
      item: () => null,
      [Symbol.iterator]: [][Symbol.iterator],
    }) as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect();
}

describe("McpFormModal with the real JsonEditor (CCS-176)", () => {
  it("keeps the user's ID and name when the config is edited after auto-fill", async () => {
    render(
      <McpFormModal
        onSave={vi.fn().mockResolvedValue(undefined)}
        onClose={vi.fn()}
        existingIds={[]}
        defaultFormat="json"
      />,
    );

    const editorDom = await waitFor(() => {
      const dom = document.querySelector(".cm-editor") as HTMLElement;
      expect(dom).not.toBeNull();
      return dom;
    });
    const view = EditorView.findFromDOM(editorDom)!;
    const replaceDoc = (text: string) =>
      act(() => {
        view.dispatch({
          changes: { from: 0, to: view.state.doc.length, insert: text },
        });
      });

    replaceDoc('"filesystem": {"command": "npx", "args": ["fs"]}');

    const idInput = screen.getByPlaceholderText(
      "mcp.form.titlePlaceholder",
    ) as HTMLInputElement;
    const nameInput = screen.getByPlaceholderText(
      "mcp.form.namePlaceholder",
    ) as HTMLInputElement;
    await waitFor(() => expect(idInput.value).toBe("filesystem"));

    fireEvent.change(idInput, { target: { value: "my-fs" } });
    fireEvent.change(nameInput, { target: { value: "My FS" } });

    act(() => {
      view.dispatch({
        changes: { from: view.state.doc.length, insert: " " },
      });
    });

    expect(idInput.value).toBe("my-fs");
    expect(nameInput.value).toBe("My FS");
  });
});
