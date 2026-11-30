import { createRef } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("@/components/UpdateBadge", () => ({
  UpdateBadge: ({ onClick }: { onClick: () => void }) => (
    <button onClick={onClick}>update-badge</button>
  ),
}));

import { navButtonsFor, AppNavButtons } from "@/app/AppNavButtons";
import { ViewToolbarActions } from "@/app/ViewToolbarActions";
import { HeaderTitle } from "@/app/HeaderTitle";
import { WindowDragBar } from "@/app/WindowDragBar";

const lookup = (obj: any, path: string) =>
  path.split(".").reduce((o, k) => o?.[k], obj);

const targets = (app: Parameters<typeof navButtonsFor>[0]) =>
  navButtonsFor(app, { skills: true, sessions: true }).map((b) =>
    "view" in b.target ? b.target.view : b.target.action,
  );

describe("AppNavButtons (REF-20)", () => {
  it("keeps the per-app button order", () => {
    expect(targets("hermes")).toEqual([
      "skills",
      "hermesMemory",
      "openHermesWebUI",
      "mcp",
    ]);
    expect(targets("openclaw")).toEqual([
      "workspace",
      "openclawEnv",
      "openclawTools",
      "openclawAgents",
      "sessions",
    ]);
    expect(targets("claude")).toEqual(["skills", "prompts", "sessions", "mcp"]);
  });

  it("every title key exists in en", () => {
    for (const app of ["hermes", "openclaw", "claude"] as const) {
      for (const b of navButtonsFor(app, { skills: true, sessions: true })) {
        expect(lookup(en, b.titleKey), b.titleKey).toBeTruthy();
      }
    }
  });

  it("collapses unsupported skills / sessions buttons instead of removing them", () => {
    render(
      <AppNavButtons
        activeApp="gemini"
        hasSkillsSupport={false}
        hasSessionSupport={true}
        onNavigate={vi.fn()}
        onOpenHermesWebUI={vi.fn()}
      />,
    );
    expect(screen.getByTitle("skills.manage").className).toContain("opacity-0");
    expect(screen.getByTitle("sessionManager.title").className).toContain(
      "opacity-100",
    );
  });

  it("routes view buttons and the Hermes WebUI action", () => {
    const onNavigate = vi.fn();
    const onOpen = vi.fn();
    render(
      <AppNavButtons
        activeApp="hermes"
        hasSkillsSupport
        hasSessionSupport
        onNavigate={onNavigate}
        onOpenHermesWebUI={onOpen}
      />,
    );
    fireEvent.click(screen.getByTitle("hermes.memory.title"));
    fireEvent.click(screen.getByTitle("hermes.webui.open"));
    expect(onNavigate).toHaveBeenCalledWith("hermesMemory");
    expect(onOpen).toHaveBeenCalledTimes(1);
  });
});

describe("ViewToolbarActions (REF-20)", () => {
  const refs = () => ({
    promptPanelRef: { current: { openAdd: vi.fn() } } as any,
    mcpPanelRef: { current: { openImport: vi.fn(), openAdd: vi.fn() } } as any,
    unifiedSkillsPanelRef: {
      current: {
        openRestoreFromBackup: vi.fn(),
        openInstallFromZip: vi.fn(),
        openImport: vi.fn(),
      },
    } as any,
    skillsPageRef: createRef<any>(),
  });

  it("drives panel handles for MCP", () => {
    const r = refs();
    render(
      <ViewToolbarActions
        currentView="mcp"
        {...r}
        skillsDiscoverySource="repos"
        hasUnmanagedSkills={false}
        onOpenSkillsDiscovery={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByText("mcp.importExisting"));
    fireEvent.click(screen.getByText("mcp.addMcp"));
    expect(r.mcpPanelRef.current.openImport).toHaveBeenCalled();
    expect(r.mcpPanelRef.current.openAdd).toHaveBeenCalled();
  });

  it("marks unmanaged skills on the import button", () => {
    render(
      <ViewToolbarActions
        currentView="skills"
        {...refs()}
        skillsDiscoverySource="repos"
        hasUnmanagedSkills
        onOpenSkillsDiscovery={vi.fn()}
      />,
    );
    expect(screen.getByTitle("skills.unmanagedAvailable")).toBeInTheDocument();
  });

  it("renders nothing for the providers view", () => {
    const { container } = render(
      <ViewToolbarActions
        currentView="providers"
        {...refs()}
        skillsDiscoverySource="repos"
        hasUnmanagedSkills={false}
        onOpenSkillsDiscovery={vi.fn()}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });
});

describe("HeaderTitle (REF-20)", () => {
  it("opens settings on the right tab and shows usage only under takeover", () => {
    const onOpenSettings = vi.fn();
    const { rerender } = render(
      <HeaderTitle
        currentView="providers"
        sharedFeatureApp="claude"
        takeoverActive={false}
        proxyRunning={false}
        onNavigate={vi.fn()}
        onOpenSettings={onOpenSettings}
      />,
    );
    expect(screen.queryByTitle("usage.title")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTitle("common.settings"));
    fireEvent.click(screen.getByText("update-badge"));
    rerender(
      <HeaderTitle
        currentView="providers"
        sharedFeatureApp="claude"
        takeoverActive
        proxyRunning
        onNavigate={vi.fn()}
        onOpenSettings={onOpenSettings}
      />,
    );
    fireEvent.click(screen.getByTitle("usage.title"));
    expect(onOpenSettings.mock.calls).toEqual([
      ["general"],
      ["about"],
      ["usage"],
    ]);
    expect(screen.getByText("CC Switch").className).toContain("emerald");
  });

  it("shows a back button on secondary views", () => {
    const onNavigate = vi.fn();
    render(
      <HeaderTitle
        currentView="mcp"
        sharedFeatureApp="claude"
        takeoverActive={false}
        proxyRunning={false}
        onNavigate={onNavigate}
        onOpenSettings={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByLabelText("a11y.back"));
    expect(onNavigate).toHaveBeenCalledWith("providers");
  });
});

describe("WindowDragBar (REF-20)", () => {
  it("hides controls when native decorations are used", () => {
    render(
      <WindowDragBar
        height={28}
        showControls={false}
        isMaximized={false}
        onMinimize={vi.fn()}
        onToggleMaximize={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    expect(screen.queryByTitle("header.windowClose")).not.toBeInTheDocument();
  });

  it("toggles maximize title and wires the buttons", () => {
    const onClose = vi.fn();
    render(
      <WindowDragBar
        height={28}
        showControls
        isMaximized
        onMinimize={vi.fn()}
        onToggleMaximize={vi.fn()}
        onClose={onClose}
      />,
    );
    expect(screen.getByTitle("header.windowRestore")).toBeInTheDocument();
    fireEvent.click(screen.getByTitle("header.windowClose"));
    expect(onClose).toHaveBeenCalled();
  });
});
