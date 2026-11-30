import { createRef } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ThemeProvider } from "@/components/theme-provider";
import { ThemeSettings } from "@/components/settings/ThemeSettings";
import { AppHeader } from "@/components/app/AppHeader";
import { COMPACT_HEADER_HEIGHT, HEADER_HEIGHT } from "@/components/app/types";
import type { Settings, VisibleApps } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/components/UpdateBadge", () => ({ UpdateBadge: () => null }));

afterEach(() => {
  localStorage.removeItem("cc-switch-density");
  delete document.documentElement.dataset.density;
});

const header = () => (
  <AppHeader
    dragBarHeight={0}
    currentView="providers"
    setCurrentView={vi.fn()}
    activeApp="claude"
    setActiveApp={vi.fn()}
    sharedFeatureApp="claude"
    visibleApps={{ claude: true } as VisibleApps}
    settingsData={{ showProfileSwitcher: false } as Settings}
    isProxyRunning={false}
    isCurrentAppTakeoverActive={false}
    hasSkillsSupport
    hasSessionSupport
    skillsDiscoverySource="repos"
    panelRefs={{
      promptPanelRef: createRef(),
      mcpPanelRef: createRef(),
      skillsPageRef: createRef(),
      unifiedSkillsPanelRef: createRef(),
    }}
    setSettingsDefaultTab={vi.fn()}
    handleOpenSkillsDiscovery={vi.fn()}
    openHermesWebUI={vi.fn()}
    setIsAddOpen={vi.fn()}
  />
);

describe("density mode (CCS-731)", () => {
  it("switches to compact from settings and persists it", async () => {
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ThemeProvider>
          <ThemeSettings />
          {header()}
        </ThemeProvider>
      </QueryClientProvider>,
    );
    const banner = document.querySelector("header.fixed") as HTMLElement;
    expect(banner).toHaveStyle({ height: `${HEADER_HEIGHT}px` });
    expect(document.documentElement.dataset.density).toBe("comfortable");

    await user.click(
      screen.getByRole("button", { name: /settings.densityCompact/ }),
    );
    expect(document.documentElement.dataset.density).toBe("compact");
    expect(localStorage.getItem("cc-switch-density")).toBe("compact");
    expect(banner).toHaveStyle({ height: `${COMPACT_HEADER_HEIGHT}px` });
  });

  it("restores the stored density", () => {
    localStorage.setItem("cc-switch-density", "compact");
    render(
      <ThemeProvider>
        <span />
      </ThemeProvider>,
    );
    expect(document.documentElement.dataset.density).toBe("compact");
  });
});
