import { useState } from "react";
import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { VisibleApps } from "@/types";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  APP_STORAGE_KEY,
  VIEW_STORAGE_KEY,
  firstVisibleApp,
  isViewAvailable,
  parentView,
  useAppNavigation,
  useLeaveGuard,
} from "@/hooks/useAppNavigation";

const ALL_VISIBLE: VisibleApps = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
};

const pressKey = (init: KeyboardEventInit, target: EventTarget = window) => {
  const event = new KeyboardEvent("keydown", {
    bubbles: true,
    cancelable: true,
    ...init,
  });
  act(() => {
    target.dispatchEvent(event);
  });
  return event;
};

/**
 * App shell stand-in: the providers view owns an Add-provider style form in a
 * FullScreenPanel, so switching views unmounts it (CCS-267).
 */
function ShellWithProviderForm() {
  const { currentView } = useAppNavigation(ALL_VISIBLE);
  return (
    <>
      <span data-testid="view">{currentView}</span>
      {currentView === "providers" && <ProviderFormPanel />}
    </>
  );
}

function ProviderFormPanel() {
  const [apiKey, setApiKey] = useState("");
  return (
    <FullScreenPanel isOpen title="Add Provider" onClose={() => {}}>
      <input
        aria-label="api key"
        value={apiKey}
        onChange={(event) => setApiKey(event.target.value)}
      />
    </FullScreenPanel>
  );
}

describe("useAppNavigation", () => {
  beforeEach(() => {
    localStorage.clear();
    document.body.style.overflow = "";
  });

  afterEach(() => {
    localStorage.clear();
    document.body.style.overflow = "";
    document.body.removeAttribute("data-scroll-locked");
  });

  it("restores the persisted app and view and persists view changes", () => {
    localStorage.setItem(APP_STORAGE_KEY, "codex");
    localStorage.setItem(VIEW_STORAGE_KEY, "mcp");

    const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
    expect(result.current.activeApp).toBe("codex");
    expect(result.current.currentView).toBe("mcp");

    act(() => result.current.setCurrentView("prompts"));
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe("prompts");
  });

  it("ignores unknown persisted values", () => {
    localStorage.setItem(APP_STORAGE_KEY, "not-an-app");
    localStorage.setItem(VIEW_STORAGE_KEY, "not-a-view");

    const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
    expect(result.current.activeApp).toBe("claude");
    expect(result.current.currentView).toBe("providers");
  });

  describe("view fallback", () => {
    it("falls back to providers when the restored view does not fit the app", () => {
      localStorage.setItem(APP_STORAGE_KEY, "claude");
      localStorage.setItem(VIEW_STORAGE_KEY, "openclawEnv");

      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      expect(result.current.currentView).toBe("providers");
    });

    it("falls back to providers when switching to an app without the view", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      act(() => result.current.setCurrentView("prompts"));
      expect(result.current.currentView).toBe("prompts");

      act(() => result.current.setActiveApp("openclaw"));
      expect(result.current.currentView).toBe("providers");
    });

    it("keeps views every app supports, such as sessions", () => {
      localStorage.setItem(APP_STORAGE_KEY, "hermes");
      localStorage.setItem(VIEW_STORAGE_KEY, "sessions");

      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      expect(result.current.currentView).toBe("sessions");
    });

    it("switches away from an app that becomes hidden", () => {
      localStorage.setItem(APP_STORAGE_KEY, "codex");
      const { result, rerender } = renderHook(
        ({ visible }) => useAppNavigation(visible),
        { initialProps: { visible: ALL_VISIBLE } },
      );
      expect(result.current.activeApp).toBe("codex");

      rerender({
        visible: { ...ALL_VISIBLE, claude: false, codex: false },
      });
      expect(result.current.activeApp).toBe("claude-desktop");
    });
  });

  describe("hotkeys", () => {
    it("Ctrl/Cmd+, opens Settings on the General tab even after another tab was used", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));

      act(() => result.current.openSettings("about"));
      expect(result.current.settingsDefaultTab).toBe("about");
      act(() => result.current.setCurrentView("providers"));

      const event = pressKey({ key: ",", ctrlKey: true });
      expect(event.defaultPrevented).toBe(true);
      expect(result.current.currentView).toBe("settings");
      expect(result.current.settingsDefaultTab).toBe("general");

      act(() => result.current.setCurrentView("providers"));
      pressKey({ key: ",", metaKey: true });
      expect(result.current.currentView).toBe("settings");
    });

    it("Ctrl/Cmd+, keeps an open FullScreenPanel form and its values (CCS-267)", () => {
      render(<ShellWithProviderForm />);
      const input = screen.getByLabelText("api key");
      fireEvent.change(input, { target: { value: "sk-pasted-key" } });

      const ctrl = pressKey({ key: ",", ctrlKey: true }, input);
      const meta = pressKey({ key: ",", metaKey: true });

      expect(ctrl.defaultPrevented).toBe(false);
      expect(meta.defaultPrevented).toBe(false);
      expect(screen.getByTestId("view")).toHaveTextContent("providers");
      expect(screen.getByLabelText("api key")).toHaveValue("sk-pasted-key");
    });

    it("Ctrl/Cmd+, does not change the view while a Radix dialog is open (CCS-267)", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      act(() => result.current.setCurrentView("mcp"));

      const { unmount } = render(
        <Dialog open>
          <DialogContent>
            <DialogTitle>Confirm</DialogTitle>
            <DialogDescription>Body</DialogDescription>
          </DialogContent>
        </Dialog>,
      );
      expect(document.body).toHaveAttribute("data-scroll-locked");

      pressKey({ key: ",", metaKey: true });
      expect(result.current.currentView).toBe("mcp");

      unmount();
      expect(document.body).not.toHaveAttribute("data-scroll-locked");
      pressKey({ key: ",", metaKey: true });
      expect(result.current.currentView).toBe("settings");
    });

    it("Escape goes back to the parent view", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));

      act(() => result.current.setCurrentView("skillsDiscovery"));
      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("skills");

      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("providers");

      const event = pressKey({ key: "Escape" });
      expect(event.defaultPrevented).toBe(false);
      expect(result.current.currentView).toBe("providers");
    });

    it("Escape is left to open modals and text inputs", () => {
      const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      act(() => result.current.setCurrentView("mcp"));

      document.body.style.overflow = "hidden";
      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("mcp");
      document.body.style.overflow = "";

      const input = document.createElement("input");
      document.body.appendChild(input);
      pressKey({ key: "Escape" }, input);
      expect(result.current.currentView).toBe("mcp");
      input.remove();

      pressKey({ key: "Escape" });
      expect(result.current.currentView).toBe("providers");
    });

    it("removes the key listener on unmount", () => {
      const removeSpy = vi.spyOn(window, "removeEventListener");
      const { unmount } = renderHook(() => useAppNavigation(ALL_VISIBLE));
      unmount();
      expect(removeSpy).toHaveBeenCalledWith("keydown", expect.any(Function));
      removeSpy.mockRestore();
    });
  });
});

describe("navigation helpers", () => {
  it("parentView maps skills discovery to skills and everything else to providers", () => {
    expect(parentView("skillsDiscovery")).toBe("skills");
    expect(parentView("mcp")).toBe("providers");
    expect(parentView("settings")).toBe("providers");
  });

  it("firstVisibleApp follows APP_IDS order", () => {
    expect(firstVisibleApp(ALL_VISIBLE)).toBe("claude");
    expect(
      firstVisibleApp({
        ...ALL_VISIBLE,
        claude: false,
        "claude-desktop": false,
        codex: false,
      }),
    ).toBe("gemini");
    expect(
      firstVisibleApp(
        Object.fromEntries(
          Object.keys(ALL_VISIBLE).map((k) => [k, false]),
        ) as unknown as VisibleApps,
      ),
    ).toBe("claude");
  });

  it("isViewAvailable uses app capabilities", () => {
    expect(isViewAvailable("providers", "openclaw")).toBe(true);
    expect(isViewAvailable("skills", "openclaw")).toBe(false);
    expect(isViewAvailable("skills", "hermes")).toBe(true);
    expect(isViewAvailable("hermesMemory", "hermes")).toBe(true);
    expect(isViewAvailable("hermesMemory", "claude")).toBe(false);
    expect(isViewAvailable("workspace", "openclaw")).toBe(true);
    expect(isViewAvailable("sessions", "claude-desktop")).toBe(true);
    expect(isViewAvailable("prompts", "claude-desktop")).toBe(true);
  });
});

describe("useLeaveGuard (CCS-286)", () => {
  function GuardedView({
    dirty,
    onLeave,
  }: {
    dirty: boolean;
    onLeave: (leave: () => void) => void;
  }) {
    const { currentView, goBack, setCurrentView, openSettings } =
      useAppNavigation(ALL_VISIBLE);
    useLeaveGuard(dirty, onLeave);
    return (
      <>
        <span data-testid="view">{currentView}</span>
        <button type="button" onClick={goBack}>
          back
        </button>
        <button type="button" onClick={() => setCurrentView("openclawTools")}>
          tools
        </button>
        <button type="button" onClick={() => openSettings()}>
          settings
        </button>
      </>
    );
  }

  beforeEach(() => {
    localStorage.setItem(APP_STORAGE_KEY, "openclaw");
    localStorage.setItem(VIEW_STORAGE_KEY, "openclawEnv");
    document.body.style.overflow = "";
  });

  afterEach(() => {
    localStorage.clear();
  });

  const view = () => screen.getByTestId("view").textContent;

  it("hands back, Escape, toolbar and Settings navigation to a dirty view's guard", () => {
    const pending: Array<() => void> = [];
    render(<GuardedView dirty onLeave={(leave) => pending.push(leave)} />);

    fireEvent.click(screen.getByText("back"));
    pressKey({ key: "Escape" });
    fireEvent.click(screen.getByText("tools"));
    fireEvent.click(screen.getByText("settings"));
    expect(pending).toHaveLength(4);
    expect(view()).toBe("openclawEnv");

    // The guard runs the navigation once the user agrees.
    act(() => pending[2]());
    expect(view()).toBe("openclawTools");
  });

  it("navigates at once while the view has no unsaved edits", () => {
    const onLeave = vi.fn();
    render(<GuardedView dirty={false} onLeave={onLeave} />);

    fireEvent.click(screen.getByText("tools"));
    expect(view()).toBe("openclawTools");
    pressKey({ key: "Escape" });
    expect(view()).toBe("providers");
    expect(onLeave).not.toHaveBeenCalled();
  });

  it("stops guarding once the view is unmounted", () => {
    const onLeave = vi.fn();
    const { unmount } = render(<GuardedView dirty onLeave={onLeave} />);
    unmount();

    const { result } = renderHook(() => useAppNavigation(ALL_VISIBLE));
    act(() => result.current.goBack());

    expect(result.current.currentView).toBe("providers");
    expect(onLeave).not.toHaveBeenCalled();
  });
});
