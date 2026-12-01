import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import "@testing-library/jest-dom";
import { QueryClientProvider } from "@tanstack/react-query";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/lib/api", () => ({
  providersApi: {
    listProjectBindings: vi.fn(async () => [
      {
        path: "/work/alive",
        app: "claude",
        providerId: "kept",
        mode: "autoSwitch",
      },
      {
        path: "/work/orphan",
        app: "claude",
        providerId: "deleted",
        mode: "projectLocal",
        managedKeys: ["env.ANTHROPIC_AUTH_TOKEN"],
      },
    ]),
    getAll: vi.fn(async () => ({
      kept: { id: "kept", name: "Kept Provider", settingsConfig: {} },
    })),
    getCurrent: vi.fn(async () => "kept"),
    bindProjectProvider: vi.fn(),
    unbindProjectProvider: vi.fn(),
  },
  settingsApi: { pickDirectory: vi.fn() },
}));

import { ProjectBindingsSection } from "@/components/settings/ProjectBindingsSection";
import { bindingsDeleteNote } from "@/hooks/useProviderBindings";

describe("project bindings (CCS-1020)", () => {
  it("flags a binding whose provider no longer exists", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProjectBindingsSection />
      </QueryClientProvider>,
    );
    await waitFor(() =>
      expect(screen.getByText("projectBindings.stale")).toBeInTheDocument(),
    );
    const rows = screen.getAllByTestId("project-binding");
    expect(rows.map((row) => row.getAttribute("data-stale"))).toEqual([
      null,
      "true",
    ]);
    expect(rows[0]).toHaveTextContent("Kept Provider");
  });

  it("names the bindings a provider delete removes", () => {
    const t = ((key: string, options?: Record<string, unknown>) =>
      `${key}:${options?.n}:${options?.paths}`) as never;
    expect(bindingsDeleteNote([], t)).toBe("");
    expect(
      bindingsDeleteNote(
        [
          {
            path: "/a",
            app: "claude",
            providerId: "p",
            mode: "autoSwitch",
          },
          {
            path: "/b",
            app: "claude",
            providerId: "p",
            mode: "projectLocal",
          },
        ],
        t,
      ),
    ).toBe("\n\nconfirm.deleteProviderBindings:2:/a\n/b");
  });
});
