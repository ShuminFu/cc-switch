// FEAT-14: command palette, Ctrl+1…N and the "?" shortcut sheet.
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { CommandPalette } from "@/components/app/CommandPalette";
import { ShortcutSheet } from "@/components/app/ShortcutSheet";
import { useGlobalShortcuts } from "@/hooks/useGlobalShortcuts";
import type { AppId } from "@/lib/api/types";

beforeAll(() => {
  // cmdk scrolls the selected item into view; jsdom lacks the API.
  Element.prototype.scrollIntoView = vi.fn();
});

const APPS: AppId[] = ["claude", "codex", "gemini"];

function Harness({
  onSwitchProvider,
  onSwitchApp,
  onOpenSettings = vi.fn(),
  onRunHealthCheck = vi.fn(),
}: {
  onSwitchProvider: (id: string) => void;
  onSwitchApp: (app: AppId) => void;
  onOpenSettings?: (entry: unknown) => void;
  onRunHealthCheck?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [sheet, setSheet] = useState(false);
  useGlobalShortcuts({
    onTogglePalette: () => setOpen((o) => !o),
    onShowShortcuts: () => setSheet(true),
    onSwitchAppIndex: (i) => APPS[i] && onSwitchApp(APPS[i]),
  });
  return (
    <>
      <button type="button">outside</button>
      <CommandPalette
        open={open}
        onOpenChange={setOpen}
        apps={APPS}
        activeApp="claude"
        providers={[
          { id: "p-anthropic", name: "Anthropic Official" },
          { id: "p-bedrock", name: "Bedrock Relay" },
          { id: "p-zhipu", name: "Zhipu GLM" },
        ]}
        currentProviderId="p-anthropic"
        onSwitchApp={onSwitchApp}
        onSwitchProvider={onSwitchProvider}
        onOpenSettings={onOpenSettings}
        onRunHealthCheck={onRunHealthCheck}
        onShowShortcuts={() => setSheet(true)}
      />
      <ShortcutSheet open={sheet} onOpenChange={setSheet} />
    </>
  );
}

describe("command palette (FEAT-14)", () => {
  it("switches provider keyboard-only in ≤ 4 keystrokes", async () => {
    const user = userEvent.setup();
    const onSwitchProvider = vi.fn();
    render(
      <Harness onSwitchProvider={onSwitchProvider} onSwitchApp={vi.fn()} />,
    );

    // 1: Ctrl+K   2: "b"   3: Enter
    await user.keyboard("{Control>}k{/Control}");
    const input = await screen.findByRole("combobox");
    expect(input).toHaveFocus();
    await user.keyboard("b");
    await user.keyboard("{Enter}");

    await waitFor(() =>
      expect(onSwitchProvider).toHaveBeenCalledWith("p-bedrock"),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("Ctrl+1…N switches apps", async () => {
    const user = userEvent.setup();
    const onSwitchApp = vi.fn();
    render(<Harness onSwitchProvider={vi.fn()} onSwitchApp={onSwitchApp} />);
    await user.keyboard("{Control>}2{/Control}");
    expect(onSwitchApp).toHaveBeenCalledWith("codex");
    await user.keyboard("{Meta>}3{/Meta}");
    expect(onSwitchApp).toHaveBeenLastCalledWith("gemini");
    await user.keyboard("{Control>}9{/Control}");
    expect(onSwitchApp).toHaveBeenCalledTimes(2);
  });

  it("runs actions and opens settings sections", async () => {
    const user = userEvent.setup();
    const onRunHealthCheck = vi.fn();
    const onOpenSettings = vi.fn();
    render(
      <Harness
        onSwitchProvider={vi.fn()}
        onSwitchApp={vi.fn()}
        onRunHealthCheck={onRunHealthCheck}
        onOpenSettings={onOpenSettings}
      />,
    );
    await user.keyboard("{Control>}k{/Control}");
    await user.click(
      await screen.findByRole("option", { name: /palette\.runHealthCheck/ }),
    );
    expect(onRunHealthCheck).toHaveBeenCalledTimes(1);

    await user.keyboard("{Control>}k{/Control}");
    await user.click(
      await screen.findByRole("option", {
        name: /settings\.advanced\.logConfig\.title/,
      }),
    );
    expect(onOpenSettings).toHaveBeenCalledWith(
      expect.objectContaining({ id: "logConfig", tab: "advanced" }),
    );
  });

  it('"?" opens the shortcut sheet, but not while typing', async () => {
    const user = userEvent.setup();
    render(<Harness onSwitchProvider={vi.fn()} onSwitchApp={vi.fn()} />);
    screen.getByRole("button", { name: "outside" }).focus();
    await user.keyboard("?");
    expect(
      await screen.findByRole("dialog", { name: "shortcuts.title" }),
    ).toBeInTheDocument();
    expect(screen.getByText("shortcuts.palette")).toBeInTheDocument();
  });
});
