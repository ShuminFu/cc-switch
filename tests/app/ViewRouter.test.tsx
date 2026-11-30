import { Suspense, createRef } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/components/agents/AgentsPanel", () => ({
  AgentsPanel: ({ onOpenChange }: { onOpenChange: () => void }) => (
    <button onClick={onOpenChange}>agents-panel</button>
  ),
}));
vi.mock("@/components/sessions/SessionManagerPage", () => ({
  SessionManagerPage: ({ appId }: { appId: string }) => (
    <div>sessions-for-{appId}</div>
  ),
}));

import { ViewRouter } from "@/app/ViewRouter";

const base = {
  sharedFeatureApp: "codex" as const,
  settingsDefaultTab: "general" as const,
  promptPanelRef: createRef<any>(),
  mcpPanelRef: createRef<any>(),
  unifiedSkillsPanelRef: createRef<any>(),
  skillsPageRef: createRef<any>(),
  onImportSuccess: vi.fn(),
  onOpenSkillsDiscovery: vi.fn(),
  onSkillsSourceChange: vi.fn(),
  providersView: <div>providers-view</div>,
};

describe("ViewRouter (REF-20)", () => {
  it("renders the injected providers view on the providers route", () => {
    render(<ViewRouter {...base} currentView="providers" onClose={vi.fn()} />);
    expect(screen.getByText("providers-view")).toBeInTheDocument();
  });

  it("lazy-loads a secondary view and wires its close to onClose", async () => {
    const onClose = vi.fn();
    render(
      <Suspense fallback={null}>
        <ViewRouter {...base} currentView="agents" onClose={onClose} />
      </Suspense>,
    );
    fireEvent.click(await screen.findByText("agents-panel"));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("providers-view")).not.toBeInTheDocument();
  });

  it("passes the shared feature app to the sessions view", async () => {
    render(
      <Suspense fallback={null}>
        <ViewRouter {...base} currentView="sessions" onClose={vi.fn()} />
      </Suspense>,
    );
    expect(await screen.findByText("sessions-for-codex")).toBeInTheDocument();
  });
});
