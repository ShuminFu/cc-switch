import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  ENV_BANNER_DISMISSED_KEY,
  useEnvConflicts,
} from "@/hooks/useEnvConflicts";
import type { EnvConflict } from "@/types/env";

const envApi = vi.hoisted(() => ({
  checkAllEnvConflicts: vi.fn(),
  checkEnvConflicts: vi.fn(),
}));

vi.mock("@/lib/api/env", () => envApi);

const conflict = (name: string, line: number): EnvConflict => ({
  varName: name,
  varValue: "sk-test",
  sourceType: "file",
  sourcePath: `/home/u/.zshrc:${line}`,
});

const a = conflict("ANTHROPIC_API_KEY", 3);
const b = conflict("ANTHROPIC_BASE_URL", 5);
const movedB = conflict("ANTHROPIC_BASE_URL", 6);

/** Render the hook and wait until the startup and app-switch checks ran. */
async function renderSettled(activeApp = "claude") {
  const view = renderHook(({ app }) => useEnvConflicts(app), {
    initialProps: { app: activeApp },
  });
  await waitFor(() => {
    expect(envApi.checkAllEnvConflicts).toHaveBeenCalledTimes(1);
    expect(envApi.checkEnvConflicts).toHaveBeenCalledTimes(1);
  });
  return view;
}

describe("useEnvConflicts", () => {
  beforeEach(() => {
    sessionStorage.clear();
    envApi.checkAllEnvConflicts.mockReset();
    envApi.checkEnvConflicts.mockReset();
    envApi.checkAllEnvConflicts.mockResolvedValue({});
    envApi.checkEnvConflicts.mockResolvedValue([]);
  });

  it("shows the banner when the startup check finds conflicts", async () => {
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a, b] });
    const { result } = await renderSettled();

    await waitFor(() => expect(result.current.showBanner).toBe(true));
    expect(result.current.conflicts).toEqual([a, b]);
  });

  it("merges the active app's conflicts on app switch by key", async () => {
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a] });
    const { result, rerender } = await renderSettled();
    await waitFor(() => expect(result.current.conflicts).toEqual([a]));

    envApi.checkEnvConflicts.mockResolvedValueOnce([a, b]);
    rerender({ app: "codex" });

    await waitFor(() => expect(result.current.conflicts).toEqual([a, b]));
    expect(envApi.checkEnvConflicts).toHaveBeenLastCalledWith("codex");
    expect(result.current.showBanner).toBe(true);
  });

  it("refresh_replaces_list_and_reshows_banner", async () => {
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a, b] });
    const { result } = await renderSettled();
    await waitFor(() => expect(result.current.showBanner).toBe(true));

    // A moved line replaces the stale entry instead of being appended.
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a, movedB] });
    await act(() => result.current.refresh());
    expect(result.current.conflicts).toEqual([a, movedB]);
    expect(result.current.showBanner).toBe(true);

    // Everything deleted: the banner hides...
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [] });
    await act(() => result.current.refresh());
    expect(result.current.conflicts).toEqual([]);
    expect(result.current.showBanner).toBe(false);

    // ...and comes back when a later refresh (e.g. after an undo) finds
    // conflicts again.
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({
      claude: [a],
      gemini: [movedB],
    });
    await act(() => result.current.refresh());
    expect(result.current.conflicts).toEqual([a, movedB]);
    expect(result.current.showBanner).toBe(true);
  });

  it("refresh_respects_session_dismissal", async () => {
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a] });
    const { result } = await renderSettled();
    await waitFor(() => expect(result.current.showBanner).toBe(true));

    act(() => result.current.dismiss());
    expect(result.current.showBanner).toBe(false);
    expect(sessionStorage.getItem(ENV_BANNER_DISMISSED_KEY)).toBe("true");

    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a, b] });
    await act(() => result.current.refresh());

    expect(result.current.conflicts).toEqual([a, b]);
    expect(result.current.showBanner).toBe(false);
  });

  it("does not show the banner at startup when dismissed this session", async () => {
    sessionStorage.setItem(ENV_BANNER_DISMISSED_KEY, "true");
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a] });
    const { result } = await renderSettled();

    await waitFor(() => expect(result.current.conflicts).toEqual([a]));
    expect(result.current.showBanner).toBe(false);
  });

  it("keeps the current list when the re-check fails", async () => {
    envApi.checkAllEnvConflicts.mockResolvedValueOnce({ claude: [a] });
    const { result } = await renderSettled();
    await waitFor(() => expect(result.current.showBanner).toBe(true));
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => undefined);

    envApi.checkAllEnvConflicts.mockRejectedValueOnce(new Error("boom"));
    await act(() => result.current.refresh());

    expect(result.current.conflicts).toEqual([a]);
    expect(result.current.showBanner).toBe(true);
    consoleError.mockRestore();
  });
});
