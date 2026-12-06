import { render, waitFor } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import JsonEditor from "@/components/JsonEditor";
import MarkdownEditor from "@/components/MarkdownEditor";

// The first dynamic import of CodeMirror can take well over waitFor's default
// 1 s while the full suite runs in parallel.
const MOUNT_TIMEOUT = { timeout: 10_000 };

describe("lazy CodeMirror editor wrappers", () => {
  // Warm the module cache so the waits below do not race the transform. The
  // wrappers still suspend once on first render, because React.lazy only
  // learns the import has settled after awaiting its promise.
  beforeAll(async () => {
    await Promise.all([
      import("@/components/JsonEditorImpl"),
      import("@/components/MarkdownEditorImpl"),
    ]);
  }, 30_000);

  it("renders a placeholder first, then mounts the real JSON editor", async () => {
    const { container } = render(
      <JsonEditor value='{"a": 1}' onChange={vi.fn()} height={240} />,
    );

    expect(container.querySelector(".cm-editor")).toBeNull();
    const placeholder = container.firstElementChild as HTMLElement | null;
    expect(placeholder?.style.height).toBe("240px");

    await waitFor(
      () => expect(container.querySelector(".cm-editor")).not.toBeNull(),
      MOUNT_TIMEOUT,
    );
    expect(container.querySelector(".cm-content")?.textContent).toContain(
      '"a": 1',
    );
  }, 15_000);

  it("mounts the real Markdown editor", async () => {
    const { container } = render(
      <MarkdownEditor value="# Title" onChange={vi.fn()} minHeight="120px" />,
    );

    await waitFor(
      () => expect(container.querySelector(".cm-editor")).not.toBeNull(),
      MOUNT_TIMEOUT,
    );
    expect(container.querySelector(".cm-content")?.textContent).toContain(
      "# Title",
    );
  }, 15_000);
});
