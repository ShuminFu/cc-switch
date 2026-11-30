import { render, waitFor } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import JsonEditor from "@/components/JsonEditor";

async function renderEditor(value: string, onChange = vi.fn()) {
  const view = render(<JsonEditor value={value} onChange={onChange} />);
  await waitFor(() =>
    expect(view.container.querySelector(".cm-editor")).not.toBeNull(),
  );
  const editor = EditorView.findFromDOM(
    view.container.querySelector<HTMLElement>(".cm-editor")!,
  )!;
  return { ...view, editor, onChange };
}

describe("JsonEditor", () => {
  it("does not echo a value prop update back through onChange", async () => {
    const { editor, onChange, rerender } = await renderEditor('{"a":1}');

    rerender(<JsonEditor value='{"a":2}' onChange={onChange} />);

    expect(editor.state.doc.toString()).toBe('{"a":2}');
    // Echoing it cost the parent a second render per update and could write
    // an older value back over a newer edit made elsewhere.
    expect(onChange).not.toHaveBeenCalled();
  });

  it("still reports the user's own edits", async () => {
    const { editor, onChange } = await renderEditor('{"a":1}');

    editor.dispatch({ changes: { from: 0, insert: " " } });

    expect(onChange).toHaveBeenCalledWith(' {"a":1}');
  });
});
