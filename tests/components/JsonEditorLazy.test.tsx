import { render, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import JsonEditor from "@/components/JsonEditor";
import MarkdownEditor from "@/components/MarkdownEditor";

describe("lazy CodeMirror editor wrappers", () => {
  it("renders a placeholder first, then mounts the real JSON editor", async () => {
    const { container } = render(
      <JsonEditor value='{"a": 1}' onChange={vi.fn()} height={240} />,
    );

    expect(container.querySelector(".cm-editor")).toBeNull();
    const placeholder = container.firstElementChild as HTMLElement | null;
    expect(placeholder?.style.height).toBe("240px");

    await waitFor(() =>
      expect(container.querySelector(".cm-editor")).not.toBeNull(),
    );
    expect(container.querySelector(".cm-content")?.textContent).toContain(
      '"a": 1',
    );
  });

  it("mounts the real Markdown editor", async () => {
    const { container } = render(
      <MarkdownEditor value="# Title" onChange={vi.fn()} minHeight="120px" />,
    );

    await waitFor(() =>
      expect(container.querySelector(".cm-editor")).not.toBeNull(),
    );
    expect(container.querySelector(".cm-content")?.textContent).toContain(
      "# Title",
    );
  });
});
