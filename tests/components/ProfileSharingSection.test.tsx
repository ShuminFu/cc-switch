import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const importJson = vi.fn();
const hookScript = vi.fn();
vi.mock("@/lib/api/profiles", () => ({
  profilesApi: {
    importJson: (...a: unknown[]) => importJson(...a),
    hookScript: (...a: unknown[]) => hookScript(...a),
  },
}));

import { ProfileSharingSection } from "@/components/profiles/ProfileSharingSection";

describe("FEAT-09: ProfileSharingSection", () => {
  it("imports pasted JSON and copies the selected shell hook", async () => {
    importJson.mockResolvedValue({ id: "p", name: "Shared" });
    hookScript.mockResolvedValue("# hook");
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });

    render(
      <QueryClientProvider client={new QueryClient()}>
        <ProfileSharingSection />
      </QueryClientProvider>,
    );
    fireEvent.change(screen.getByLabelText("profiles.importTitle"), {
      target: { value: '{"format":"cc-switch-profile"}' },
    });
    fireEvent.click(screen.getByRole("button", { name: /profiles.import$/ }));
    await waitFor(() =>
      expect(importJson).toHaveBeenCalledWith('{"format":"cc-switch-profile"}'),
    );

    fireEvent.change(screen.getByLabelText("profiles.hookShell"), {
      target: { value: "fish" },
    });
    fireEvent.click(screen.getByRole("button", { name: /profiles.copyHook/ }));
    await waitFor(() => expect(hookScript).toHaveBeenCalledWith("fish"));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("# hook"));
  });
});
