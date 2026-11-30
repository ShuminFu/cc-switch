import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProfileManageDialog } from "@/components/profiles/ProfileManageDialog";
import { createTestQueryClient } from "../utils/testQueryClient";

const profilesApi = vi.hoisted(() => ({
  list: vi.fn(),
  update: vi.fn(),
  delete: vi.fn(),
  exportJson: vi.fn(),
  importJson: vi.fn(),
  hookScript: vi.fn(),
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@/lib/api/profiles", () => ({ profilesApi }));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

const emptyPayload = { providers: {}, mcp: {}, skills: {}, prompts: {} };

function renderDialog(onClose = vi.fn()) {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProfileManageDialog isOpen onClose={onClose} />
    </QueryClientProvider>,
  );
  return { onClose };
}

const rowOf = (name: string) =>
  screen.getByText(name).parentElement as HTMLElement;

describe("ProfileManageDialog", () => {
  beforeEach(() => {
    Object.values(profilesApi).forEach((fn) => fn.mockReset());
    profilesApi.list.mockResolvedValue({
      profiles: [
        { id: "work", name: "Work", payload: emptyPayload },
        { id: "home", name: "Home", payload: emptyPayload },
      ],
      currentIds: { claude: "work", claudeDesktop: null, codex: null },
    });
    profilesApi.update.mockResolvedValue(undefined);
    profilesApi.delete.mockResolvedValue(undefined);
  });

  it("shows the empty state", async () => {
    profilesApi.list.mockResolvedValue({
      profiles: [],
      currentIds: { claude: null, claudeDesktop: null, codex: null },
    });
    renderDialog();
    expect(await screen.findByText("profiles.empty")).toBeInTheDocument();
  });

  it("renames a profile with Enter", async () => {
    const user = userEvent.setup();
    renderDialog();
    await screen.findByText("Work");

    await user.click(
      within(rowOf("Work")).getByRole("button", { name: "profiles.rename" }),
    );
    const input = screen.getByDisplayValue("Work");
    await user.clear(input);
    await user.type(input, "  Office  {Enter}");

    await waitFor(() =>
      expect(profilesApi.update).toHaveBeenCalledWith("work", {
        name: "Office",
        resnapshot: undefined,
        scope: undefined,
      }),
    );
    await waitFor(() =>
      expect(screen.queryByDisplayValue(/Office/)).not.toBeInTheDocument(),
    );
  });

  it("does not save an empty name and cancels with Escape", async () => {
    const user = userEvent.setup();
    renderDialog();
    await screen.findByText("Home");

    await user.click(
      within(rowOf("Home")).getByRole("button", { name: "profiles.rename" }),
    );
    const input = screen.getByDisplayValue("Home");
    await user.clear(input);
    expect(
      screen.getByRole("button", { name: "common.confirm" }),
    ).toBeDisabled();

    await user.type(input, "{Escape}");
    expect(screen.getByText("Home")).toBeInTheDocument();
    expect(profilesApi.update).not.toHaveBeenCalled();
  });

  it("deletes a profile only after confirmation", async () => {
    const user = userEvent.setup();
    renderDialog();
    await screen.findByText("Home");

    await user.click(
      within(rowOf("Home")).getByRole("button", { name: "profiles.delete" }),
    );
    expect(
      await screen.findByText("profiles.deleteConfirmTitle"),
    ).toBeInTheDocument();
    expect(profilesApi.delete).not.toHaveBeenCalled();

    const confirmButtons = screen.getAllByRole("button", {
      name: "common.confirm",
    });
    await user.click(confirmButtons[confirmButtons.length - 1]);

    await waitFor(() =>
      expect(profilesApi.delete).toHaveBeenCalledWith("home"),
    );
  });

  it("copies the profile export to the clipboard", async () => {
    const user = userEvent.setup();
    // userEvent.setup() installs its own clipboard stub; spy on it.
    const writeText = vi
      .spyOn(navigator.clipboard, "writeText")
      .mockResolvedValue(undefined);
    profilesApi.exportJson.mockResolvedValue('{"format":"cc-switch-profile"}');
    renderDialog();
    await screen.findByText("Work");

    await user.click(
      within(rowOf("Work")).getByRole("button", { name: "profiles.export" }),
    );

    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith('{"format":"cc-switch-profile"}'),
    );
    expect(profilesApi.exportJson).toHaveBeenCalledWith("work");
    expect(toastSuccess).toHaveBeenCalledWith("profiles.exportCopied");
  });

  it("closes from the footer button", async () => {
    const user = userEvent.setup();
    const { onClose } = renderDialog();
    await screen.findByText("Work");
    await user.click(screen.getByRole("button", { name: "common.close" }));
    expect(onClose).toHaveBeenCalled();
  });
});
