import { act, renderHook, waitFor } from "@testing-library/react";
import { useState } from "react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { server } from "../msw/server";
import { fakeEditCodexToml } from "../msw/codexTomlFake";
import { useCodexTomlEditor, useCodexTomlFields } from "@/hooks/useCodexToml";
import type { CodexTomlEdit } from "@/lib/api/codexToml";

const TAURI = "http://tauri.local";

/** Edit requests resolve only when the test releases them. */
function holdEdits() {
  const calls: Array<{
    configText: string;
    edits: CodexTomlEdit[];
    release: () => void;
  }> = [];
  server.use(
    http.post(`${TAURI}/codex_toml_edit`, async ({ request }) => {
      const body = (await request.json()) as {
        configText: string;
        edits: CodexTomlEdit[];
      };
      let release!: () => void;
      const gate = new Promise<void>((resolve) => (release = resolve));
      calls.push({ ...body, release });
      await gate;
      try {
        return HttpResponse.json(
          fakeEditCodexToml(body.configText, body.edits),
        );
      } catch (error) {
        return new HttpResponse(String(error), { status: 500 });
      }
    }),
  );
  return calls;
}

function useHarness(initial: string) {
  const [text, setText] = useState(initial);
  const editor = useCodexTomlEditor(text, setText);
  return { text, setText, editor };
}

const BASE =
  'model_provider = "custom"\n\n[model_providers.custom]\nname = "x"\n';

describe("REF-17 useCodexTomlEditor", () => {
  it("coalesces fast field edits and never applies a stale result", async () => {
    const calls = holdEdits();
    const { result } = renderHook(() => useHarness(BASE));

    act(() => result.current.editor.apply([{ op: "setBaseUrl", value: "h" }]));
    await waitFor(() => expect(calls).toHaveLength(1));
    // Typed while the first request is in flight: only the last value is sent.
    act(() => result.current.editor.apply([{ op: "setBaseUrl", value: "ht" }]));
    act(() =>
      result.current.editor.apply([{ op: "setBaseUrl", value: "htt" }]),
    );

    act(() => calls[0].release());
    await waitFor(() => expect(calls).toHaveLength(2));
    expect(calls[1].edits).toEqual([{ op: "setBaseUrl", value: "htt" }]);
    act(() => calls[1].release());

    await waitFor(() =>
      expect(result.current.text).toContain('base_url = "htt"'),
    );
    expect(result.current.editor.isBusy()).toBe(false);
  });

  it("re-applies edits when the user typed in the TOML while a request was in flight", async () => {
    const calls = holdEdits();
    const { result } = renderHook(() => useHarness(BASE));

    act(() =>
      result.current.editor.apply([{ op: "setModel", value: "gpt-5.6" }]),
    );
    await waitFor(() => expect(calls).toHaveLength(1));
    const typed = `${BASE}# my note\n`;
    act(() => result.current.setText(typed));
    act(() => calls[0].release());

    // The first result was computed from the old text and is dropped.
    await waitFor(() => expect(calls).toHaveLength(2));
    expect(calls[1].configText).toBe(typed);
    act(() => calls[1].release());
    await waitFor(() => expect(result.current.text).toContain("gpt-5.6"));
  });

  it("keeps the user's invalid TOML and applies field edits once it parses", async () => {
    const invalid = 'model_provider = "custom"\n[model_providers.custom\n';
    const { result } = renderHook(() => useHarness(invalid));

    act(() =>
      result.current.editor.apply([
        { op: "setBaseUrl", value: "https://a/v1" },
      ]),
    );
    await waitFor(() =>
      expect(result.current.editor.blockedError).toBeTruthy(),
    );
    // Nothing replaced the user's text.
    expect(result.current.text).toBe(invalid);
    expect(result.current.editor.isBusy()).toBe(true);
    await expect(result.current.editor.whenIdle()).resolves.toBe(invalid);

    // The user fixes the header: the waiting edit lands.
    act(() => result.current.setText(BASE));
    await waitFor(() =>
      expect(result.current.text).toContain('base_url = "https://a/v1"'),
    );
    expect(result.current.editor.blockedError).toBeNull();
  });

  it("cancel drops edits queued for a replaced text", async () => {
    const calls = holdEdits();
    const { result } = renderHook(() => useHarness(BASE));

    act(() =>
      result.current.editor.apply([{ op: "setBaseUrl", value: "old" }]),
    );
    await waitFor(() => expect(calls).toHaveLength(1));
    act(() => {
      result.current.editor.cancel();
      result.current.setText('model = "preset"\n');
    });
    act(() => calls[0].release());

    await expect(result.current.editor.whenIdle()).resolves.toBe(
      'model = "preset"\n',
    );
    expect(calls).toHaveLength(1);
    expect(result.current.text).toBe('model = "preset"\n');
  });
});

describe("REF-17 useCodexTomlFields", () => {
  it("reports fields of the latest text and a parse error without dropping them", async () => {
    const { result, rerender } = renderHook(
      ({ text }) => useCodexTomlFields(text),
      { initialProps: { text: 'model = "a"\n' } },
    );
    await waitFor(() => expect(result.current.fields?.model).toBe("a"));

    rerender({ text: "model = " });
    await waitFor(() => expect(result.current.error).toBeTruthy());
    // Last good fields are kept while the text is invalid.
    expect(result.current.fields?.model).toBe("a");
    expect(result.current.fieldsText).toBe('model = "a"\n');

    rerender({ text: 'model = "b"\n' });
    await waitFor(() => expect(result.current.fields?.model).toBe("b"));
    expect(result.current.error).toBeNull();
  });
});
