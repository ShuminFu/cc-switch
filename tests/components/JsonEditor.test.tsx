import { act, fireEvent, render } from "@testing-library/react";
import { EditorView } from "codemirror";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import JsonEditor from "@/components/JsonEditor";
import MarkdownEditor from "@/components/MarkdownEditor";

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

const constructed = vi.hoisted(() => ({ count: 0 }));

// Count EditorView constructions without changing behaviour.
vi.mock("codemirror", async () => {
  const actual =
    await vi.importActual<typeof import("codemirror")>("codemirror");
  class CountingEditorView extends actual.EditorView {
    constructor(...args: ConstructorParameters<typeof actual.EditorView>) {
      super(...args);
      constructed.count += 1;
    }
  }
  return { ...actual, EditorView: CountingEditorView };
});

const getView = (container: HTMLElement) => {
  const dom = container.querySelector(".cm-editor") as HTMLElement;
  const view = EditorView.findFromDOM(dom);
  expect(view).not.toBeNull();
  return view!;
};

const typeAtEnd = (view: EditorView, text: string) => {
  act(() => {
    view.dispatch({
      changes: { from: view.state.doc.length, insert: text },
    });
  });
};

const sources = import.meta.glob("../../src/components/**/*.{ts,tsx}", {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

describe("CodeMirror editor wrappers (CCS-176)", () => {
  afterEach(() => {
    document.documentElement.classList.remove("dark");
    constructed.count = 0;
  });

  it("JsonEditor calls only the latest onChange", () => {
    const first = vi.fn();
    const second = vi.fn();
    const { container, rerender } = render(
      <JsonEditor value="{}" onChange={first} />,
    );
    rerender(<JsonEditor value="{}" onChange={second} />);

    typeAtEnd(getView(container), " ");

    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledWith("{} ");
  });

  it("MarkdownEditor calls only the latest onChange", () => {
    const first = vi.fn();
    const second = vi.fn();
    const { container, rerender } = render(
      <MarkdownEditor value="# a" onChange={first} />,
    );
    rerender(<MarkdownEditor value="# a" onChange={second} />);

    typeAtEnd(getView(container), "b");

    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledWith("# ab");
  });

  it("MarkdownEditor does not report a new value prop as an edit (CCS-266 follow-up)", () => {
    const onChange = vi.fn();
    const { container, rerender } = render(
      <MarkdownEditor value="# a" onChange={onChange} />,
    );

    rerender(<MarkdownEditor value="# from disk" onChange={onChange} />);
    expect(getView(container).state.doc.toString()).toBe("# from disk");
    expect(onChange).not.toHaveBeenCalled();

    typeAtEnd(getView(container), "!");
    expect(onChange).toHaveBeenCalledWith("# from disk!");
  });

  it("JsonEditor does not report a new value prop as an edit (CCS-266 follow-up)", () => {
    const onChange = vi.fn();
    const { container, rerender } = render(
      <JsonEditor value="{}" onChange={onChange} />,
    );

    rerender(<JsonEditor value='{"a":1}' onChange={onChange} />);
    expect(getView(container).state.doc.toString()).toBe('{"a":1}');
    expect(onChange).not.toHaveBeenCalled();

    typeAtEnd(getView(container), " ");
    expect(onChange).toHaveBeenCalledWith('{"a":1} ');
  });

  it("JsonEditor reports a Format once, not again when the value comes back", () => {
    const onChange = vi.fn();
    function Harness() {
      const [value, setValue] = useState('{"a":1}');
      return (
        <JsonEditor
          value={value}
          onChange={(next) => {
            onChange(next);
            setValue(next);
          }}
        />
      );
    }
    const { container, getByRole } = render(<Harness />);

    fireEvent.click(getByRole("button"));

    expect(getView(container).state.doc.toString()).toBe('{\n  "a": 1\n}');
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith('{\n  "a": 1\n}');
  });

  it("keeps the same EditorView and undo history across a theme toggle", async () => {
    const onChange = vi.fn();
    const { container, rerender } = render(
      <JsonEditor value="{}" onChange={onChange} />,
    );
    const view = getView(container);
    typeAtEnd(view, "\n");

    // html.dark toggled (followed via useDarkMode)...
    await act(async () => {
      document.documentElement.classList.add("dark");
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(getView(container)).toBe(view);

    // ...and an explicit darkMode prop change
    rerender(<JsonEditor value="{}" onChange={onChange} darkMode={false} />);
    rerender(<JsonEditor value="{}" onChange={onChange} darkMode />);
    expect(getView(container)).toBe(view);

    // Mod-z (Ctrl on non-mac) runs the history undo command from basicSetup
    fireEvent.keyDown(view.contentDOM, {
      key: "z",
      code: "KeyZ",
      ctrlKey: true,
    });
    expect(view.state.doc.toString()).toBe("{}");
  });

  it("constructs exactly one EditorView when opened in dark mode", async () => {
    document.documentElement.classList.add("dark");
    constructed.count = 0;
    render(<JsonEditor value="{}" onChange={vi.fn()} />);
    render(<MarkdownEditor value="x" onChange={vi.fn()} />);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(constructed.count).toBe(2);
  });

  it("forwards id to the editable content element", () => {
    const { container } = render(
      <JsonEditor id="cfg" value="{}" onChange={vi.fn()} />,
    );
    expect(container.querySelector(".cm-content")?.id).toBe("cfg");
  });

  it("no component creates its own dark-mode MutationObserver", () => {
    const offenders = Object.entries(sources)
      .filter(([, code]) => code.includes("new MutationObserver"))
      .map(([file]) => file);
    expect(offenders).toEqual([]);
  });
});
