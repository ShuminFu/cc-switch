import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import JsonEditor from "@/components/JsonEditor";
import MarkdownEditor from "@/components/MarkdownEditor";

// PERF-01: the editors load CodeMirror on first render instead of with the
// initial bundle; the wrappers must still render a working editor.
describe("lazily loaded editors", () => {
  it("JsonEditor shows a placeholder, then the CodeMirror editor", async () => {
    const { container } = render(
      <JsonEditor value='{"a": 1}' onChange={() => {}} rows={4} />,
    );
    expect(container.querySelector('[aria-busy="true"]')).not.toBeNull();
    const editor = await screen.findByRole("textbox");
    expect(editor.textContent).toContain('"a"');
  });

  it("MarkdownEditor renders the CodeMirror editor", async () => {
    render(<MarkdownEditor value="# Title" onChange={() => {}} />);
    const editor = await screen.findByRole("textbox");
    expect(editor.textContent).toContain("# Title");
  });
});
