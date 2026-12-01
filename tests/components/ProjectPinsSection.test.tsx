import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const pin = vi.fn();
const list = vi.fn();

vi.mock("@/lib/api/projectPins", () => ({
  projectPinsApi: {
    list: (...args: unknown[]) => list(...args),
    pin: (...args: unknown[]) => pin(...args),
    unpin: vi.fn(),
  },
}));

vi.mock("@/lib/api/settings", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api/settings")>();
  return {
    ...actual,
    settingsApi: {
      ...actual.settingsApi,
      pickDirectory: async () => "/work/app",
    },
  };
});

vi.mock("@/lib/api/providers", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api/providers")>();
  return {
    ...actual,
    providersApi: {
      ...actual.providersApi,
      getAll: async (app: string) =>
        app === "claude" ? { k: { id: "k", name: "Kimi" } } : {},
    },
  };
});

import { ProjectPinsSection } from "@/components/agentConfig/ProjectPinsSection";

describe("AG-01: project pins", () => {
  it("pins the chosen provider for the chosen project", async () => {
    list.mockResolvedValue([]);
    pin.mockResolvedValue({ mode: "file", files: [], warnings: [] });
    render(<ProjectPinsSection />);
    fireEvent.click(
      screen.getByRole("button", { name: /agentConfig.pins.chooseProject/ }),
    );
    expect(await screen.findByText("/work/app")).toBeInTheDocument();
    await screen.findByRole("option", { name: "Kimi" });
    const pinButtons = screen.getAllByRole("button", {
      name: /agentConfig.pins.pin$/,
    });
    fireEvent.click(pinButtons[0]);
    await waitFor(() =>
      expect(pin).toHaveBeenCalledWith("/work/app", "claude", "k"),
    );
  });
});
