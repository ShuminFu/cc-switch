import { render } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { beforeAll, describe, expect, it, vi } from "vitest";
import JsonEditor from "@/components/JsonEditor";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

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

describe("JsonEditor", () => {
  it("invokes the latest onChange after rerender", () => {
    const onA = vi.fn();
    const onB = vi.fn();
    const { container, rerender } = render(
      <JsonEditor value="{}" onChange={onA} />,
    );
    rerender(<JsonEditor value="{}" onChange={onB} />);

    const view = getView(container);
    view.dispatch({ changes: { from: 0, insert: "x" } });

    expect(onB).toHaveBeenCalledTimes(1);
    expect(onB).toHaveBeenCalledWith("x{}");
    expect(onA).not.toHaveBeenCalled();
  });

  it("does not echo external value updates", () => {
    const onChange = vi.fn();
    const { container, rerender } = render(
      <JsonEditor value='{"a":1}' onChange={onChange} />,
    );
    const view = getView(container);

    rerender(<JsonEditor value='{"b":2}' onChange={onChange} />);

    expect(onChange).not.toHaveBeenCalled();
    expect(view.state.doc.toString()).toBe('{"b":2}');
  });

  it("format calls the newest onChange with the formatted text", () => {
    const onA = vi.fn();
    const onB = vi.fn();
    const { getByRole, rerender } = render(
      <JsonEditor value='{"a":1}' onChange={onA} />,
    );
    rerender(<JsonEditor value='{"a":1}' onChange={onB} />);

    getByRole("button").click();

    expect(onA).not.toHaveBeenCalled();
    expect(onB).toHaveBeenCalledTimes(1);
    expect(onB).toHaveBeenCalledWith(JSON.stringify({ a: 1 }, null, 2));
  });
});
