import { describe, expect, it, vi, beforeEach } from "vitest";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { LiveChangeReviewDialog } from "@/components/ux/LiveChangeReviewDialog";
import { useSwitchReview } from "@/hooks/useSwitchReview";
import { isReviewEnabled } from "@/lib/reviewPrefs";
import type { LiveChangePreview } from "@/lib/api";
import type { Provider } from "@/types";
import { server } from "../msw/server";
import { expectNoSeriousA11yViolations } from "../utils/axe";

const preview: LiveChangePreview = {
  app: "claude",
  providerId: "b",
  proxyManaged: false,
  files: [
    {
      path: "/home/u/.claude/settings.json",
      before:
        '{\n  "ANTHROPIC_AUTH_TOKEN": "••••1a2b",\n  "URL": "https://a"\n}',
      after:
        '{\n  "ANTHROPIC_AUTH_TOKEN": "••••9f9f",\n  "URL": "https://b"\n}',
    },
  ],
};
const provider = { id: "b", name: "Beta", settingsConfig: {} } as Provider;

describe("UX-07 review changes before switching", () => {
  beforeEach(() => localStorage.clear());

  it("is off by default and switches without a preview", async () => {
    let previews = 0;
    server.use(
      http.post("http://tauri.local/preview_provider_switch", () => {
        previews += 1;
        return HttpResponse.json(preview);
      }),
    );
    const switchProvider = vi.fn();
    const { result } = renderHook(() =>
      useSwitchReview("claude", switchProvider),
    );
    expect(result.current.enabled).toBe(false);
    await act(() => result.current.requestSwitch(provider));
    expect(switchProvider).toHaveBeenCalledWith(provider);
    expect(previews).toBe(0);
  });

  it("when enabled, shows the backend dry-run and switches only on confirm", async () => {
    const requests: unknown[] = [];
    server.use(
      http.post(
        "http://tauri.local/preview_provider_switch",
        async ({ request }) => {
          requests.push(await request.json());
          return HttpResponse.json(preview);
        },
      ),
    );
    const switchProvider = vi.fn();
    const { result } = renderHook(() =>
      useSwitchReview("claude", switchProvider),
    );
    act(() => result.current.setEnabled(true));
    // Remembered per action.
    expect(isReviewEnabled("switch")).toBe(true);

    await act(() => result.current.requestSwitch(provider));
    expect(requests).toEqual([{ app: "claude", id: "b" }]);
    expect(switchProvider).not.toHaveBeenCalled();
    expect(result.current.pending?.preview.files).toHaveLength(1);

    await act(() => result.current.confirm());
    expect(switchProvider).toHaveBeenCalledWith(provider);
    expect(result.current.pending).toBeNull();
  });

  it("skips the dialog when the proxy owns the live config", async () => {
    server.use(
      http.post("http://tauri.local/preview_provider_switch", () =>
        HttpResponse.json({ ...preview, proxyManaged: true, files: [] }),
      ),
    );
    const switchProvider = vi.fn();
    const { result } = renderHook(() =>
      useSwitchReview("claude", switchProvider),
    );
    act(() => result.current.setEnabled(true));
    await act(() => result.current.requestSwitch(provider));
    expect(switchProvider).toHaveBeenCalled();
    expect(result.current.pending).toBeNull();
  });

  it("renders a per-file diff with masked secrets and is accessible", async () => {
    const onConfirm = vi.fn();
    const onAlways = vi.fn();
    render(
      <LiveChangeReviewDialog
        open
        title="Review"
        preview={preview}
        alwaysReview
        onAlwaysReviewChange={onAlways}
        onConfirm={onConfirm}
        onCancel={vi.fn()}
      />,
    );
    const region = screen.getByRole("region", {
      name: "/home/u/.claude/settings.json",
    });
    expect(region.textContent).toContain("https://b");
    expect(region.textContent).toContain("••••9f9f");
    expect(region.textContent).not.toMatch(/sk-/);
    fireEvent.click(screen.getByRole("checkbox"));
    expect(onAlways).toHaveBeenCalledWith(false);
    fireEvent.click(screen.getByRole("button", { name: "ux.review.apply" }));
    expect(onConfirm).toHaveBeenCalled();
    await waitFor(() => expectNoSeriousA11yViolations());
  });
});
