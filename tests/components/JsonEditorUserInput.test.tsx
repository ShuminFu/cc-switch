import { render, waitFor } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import JsonEditor from "@/components/JsonEditorImpl";

// The first CodeMirror import can be slow while the full suite runs.
const MOUNT_TIMEOUT = { timeout: 10_000 };

// jsdom has no layout; CodeMirror measures selection rects after each edit.
const originalGetClientRects = Range.prototype.getClientRects;
beforeAll(() => {
  Range.prototype.getClientRects = () =>
    [] as unknown as ReturnType<Range["getClientRects"]>;
});
afterAll(() => {
  Range.prototype.getClientRects = originalGetClientRects;
});

const renderEditor = async (value: string) => {
  const onChange = vi.fn();
  const onInput = vi.fn();
  const view = render(
    <div onInput={onInput}>
      <JsonEditor value={value} onChange={onChange} />
    </div>,
  );
  await waitFor(
    () => expect(view.container.querySelector(".cm-editor")).not.toBeNull(),
    MOUNT_TIMEOUT,
  );
  const editor = EditorView.findFromDOM(
    view.container.querySelector(".cm-editor") as HTMLElement,
  );
  if (!editor) throw new Error("CodeMirror view not found");
  return { ...view, editor, onChange, onInput };
};

describe("JsonEditor input events", () => {
  it.each(["input.paste", "delete.backward", "input", "undo"])(
    "emits a bubbling input event for a %s edit CodeMirror handles itself",
    async (userEvent) => {
      const { editor, onChange, onInput } = await renderEditor('{"a": 1}');

      editor.dispatch({
        changes: { from: 0, to: editor.state.doc.length, insert: "{}" },
        userEvent,
      });

      expect(onChange).toHaveBeenLastCalledWith("{}");
      expect(onInput).toHaveBeenCalledTimes(1);
    },
    15_000,
  );

  it("stays silent for programmatic changes", async () => {
    const { editor, rerender, onChange, onInput } =
      await renderEditor('{"a": 1}');

    rerender(
      <div onInput={onInput}>
        <JsonEditor value='{"b": 2}' onChange={onChange} />
      </div>,
    );
    editor.dispatch({ changes: { from: 0, insert: " " } });

    expect(onChange).toHaveBeenCalledWith('{"b": 2}');
    expect(onInput).not.toHaveBeenCalled();
  }, 15_000);
});
