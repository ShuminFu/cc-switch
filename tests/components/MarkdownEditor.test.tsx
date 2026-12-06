import { render } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { beforeAll, describe, expect, it, vi } from "vitest";
import MarkdownEditor from "@/components/MarkdownEditor";

// jsdom does not implement layout measurement on Range; CodeMirror needs it.
beforeAll(() => {
  const proto = Range.prototype as unknown as {
    getBoundingClientRect?: () => DOMRect;
    getClientRects?: () => DOMRectList;
  };
  if (typeof proto.getBoundingClientRect !== "function") {
    proto.getBoundingClientRect = () => new DOMRect(0, 0, 0, 0);
  }
  if (typeof proto.getClientRects !== "function") {
    proto.getClientRects = () =>
      ({
        length: 0,
        item: () => null,
        [Symbol.iterator]: function* () {},
      }) as unknown as DOMRectList;
  }
});

const getView = (container: HTMLElement): EditorView => {
  const editor = container.querySelector(".cm-editor") as HTMLElement;
  expect(editor).not.toBeNull();
  return EditorView.findFromDOM(editor)!;
};

describe("MarkdownEditor", () => {
  it("invokes the latest onChange after rerender", () => {
    const onA = vi.fn();
    const onB = vi.fn();
    const { container, rerender } = render(
      <MarkdownEditor value="# hi" onChange={onA} />,
    );
    rerender(<MarkdownEditor value="# hi" onChange={onB} />);

    const view = getView(container);
    view.dispatch({ changes: { from: 0, insert: "x" } });

    expect(onB).toHaveBeenCalledTimes(1);
    expect(onB).toHaveBeenCalledWith("x# hi");
    expect(onA).not.toHaveBeenCalled();
  });

  it("does not echo external value updates", () => {
    const onChange = vi.fn();
    const { container, rerender } = render(
      <MarkdownEditor value="first" onChange={onChange} />,
    );
    const view = getView(container);

    rerender(<MarkdownEditor value="second" onChange={onChange} />);

    expect(onChange).not.toHaveBeenCalled();
    expect(view.state.doc.toString()).toBe("second");
  });
});
