/** Daily memory panel: list, open, save and create today's file (CCS-1406). */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import DailyMemoryPanel from "@/components/workspace/DailyMemoryPanel";
import { server } from "../msw/server";

const TAURI = "http://tauri.local";

vi.mock("@/components/MarkdownEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="memory-editor"
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ),
}));

function useMemoryFiles() {
  const writes: Array<{ filename: string; content: string }> = [];
  server.use(
    http.post(`${TAURI}/list_daily_memory_files`, () =>
      HttpResponse.json([
        {
          filename: "2026-11-30.md",
          date: "2026-11-30",
          sizeBytes: 2048,
          modifiedAt: 0,
          preview: "Shipped the release",
        },
      ]),
    ),
    http.post(`${TAURI}/read_daily_memory_file`, () =>
      HttpResponse.json("# Notes\nShipped the release"),
    ),
    http.post(`${TAURI}/write_daily_memory_file`, async ({ request }) => {
      writes.push(
        (await request.json()) as { filename: string; content: string },
      );
      return HttpResponse.json(null);
    }),
  );
  return writes;
}

describe("DailyMemoryPanel", () => {
  it("lists files with a preview and size", async () => {
    useMemoryFiles();
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    expect(await screen.findByText("Shipped the release")).toBeInTheDocument();
    expect(screen.getByText("2.0 KB")).toBeInTheDocument();
  });

  it("opens a file, edits and saves it", async () => {
    const writes = useMemoryFiles();
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    fireEvent.click(await screen.findByText("Shipped the release"));
    const editor = (await screen.findByLabelText(
      "memory-editor",
    )) as HTMLTextAreaElement;
    await waitFor(() => expect(editor.value).toContain("# Notes"));
    fireEvent.change(editor, { target: { value: "# Notes\nMore" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(writes).toEqual([
        { filename: "2026-11-30.md", content: "# Notes\nMore" },
      ]),
    );
  });

  it("creates today's file", async () => {
    useMemoryFiles();
    render(<DailyMemoryPanel isOpen onClose={vi.fn()} />);
    fireEvent.click(
      await screen.findByRole("button", {
        name: /workspace.dailyMemory.createToday/,
      }),
    );
    const today = new Date();
    const name = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}.md`;
    expect(
      await screen.findByText(new RegExp(`workspace.editing|${name}`)),
    ).toBeInTheDocument();
  });
});
