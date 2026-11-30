import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  patch: vi.fn(),
  settings: { data: undefined as unknown },
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock("@/lib/api/settings", () => ({
  settingsApi: { patch: mocks.patch },
}));
vi.mock("@/lib/query", () => ({
  useSettingsQuery: () => mocks.settings,
}));
vi.mock("sonner", () => ({
  toast: { success: mocks.toastSuccess, error: mocks.toastError },
}));

import { ProfileDirectoryRules } from "@/components/profiles/ProfileDirectoryRules";

const profiles = [
  { id: "work", name: "Work" },
  { id: "oss", name: "Open Source" },
];

function renderRules(props: { profiles?: typeof profiles } = {}) {
  const client = new QueryClient();
  const invalidate = vi.spyOn(client, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  render(<ProfileDirectoryRules profiles={props.profiles ?? profiles} />, {
    wrapper,
  });
  return { invalidate };
}

const pathInputs = () =>
  screen.queryAllByPlaceholderText(/profiles\.directoryRules\.pathPlaceholder/);
const profileSelects = () =>
  screen.queryAllByRole("combobox", {
    name: "profiles.directoryRules.profile",
  });
const saveButton = () => screen.getByRole("button", { name: "common.save" });

describe("ProfileDirectoryRules (FEAT-10)", () => {
  beforeEach(() => {
    mocks.patch.mockReset().mockResolvedValue(true);
    mocks.toastSuccess.mockReset();
    mocks.toastError.mockReset();
    mocks.settings.data = {
      profileDirectoryRules: [{ path: "~/work", profileId: "work" }],
    };
  });

  it("shows the saved rules with their project", () => {
    renderRules();
    expect(pathInputs()).toHaveLength(1);
    expect(pathInputs()[0]).toHaveValue("~/work");
    expect(profileSelects()[0]).toHaveValue("work");
    expect(saveButton()).toBeDisabled();
  });

  it("adds a rule and saves trimmed, complete rules only", async () => {
    const { invalidate } = renderRules();
    fireEvent.click(
      screen.getByRole("button", { name: /profiles\.directoryRules\.add/ }),
    );
    expect(pathInputs()).toHaveLength(2);
    fireEvent.change(pathInputs()[1], {
      target: { value: "  ~/code/oss/**  " },
    });
    fireEvent.change(profileSelects()[1], { target: { value: "oss" } });
    // An incomplete third row is dropped on save.
    fireEvent.click(
      screen.getByRole("button", { name: /profiles\.directoryRules\.add/ }),
    );
    fireEvent.change(pathInputs()[2], { target: { value: "/tmp/x" } });

    expect(saveButton()).toBeEnabled();
    fireEvent.click(saveButton());

    await waitFor(() =>
      expect(mocks.patch).toHaveBeenCalledWith({
        profileDirectoryRules: [
          { path: "~/work", profileId: "work" },
          { path: "~/code/oss/**", profileId: "oss" },
        ],
      }),
    );
    await waitFor(() =>
      expect(mocks.toastSuccess).toHaveBeenCalledWith(
        "profiles.directoryRules.saved",
      ),
    );
    expect(invalidate).toHaveBeenCalled();
    await waitFor(() => expect(saveButton()).toBeDisabled());
  });

  it("deletes a rule", async () => {
    renderRules();
    fireEvent.click(screen.getByRole("button", { name: "a11y.delete" }));
    expect(pathInputs()).toHaveLength(0);
    fireEvent.click(saveButton());
    await waitFor(() =>
      expect(mocks.patch).toHaveBeenCalledWith({ profileDirectoryRules: [] }),
    );
  });

  it("keeps the edits and reports the error when saving fails", async () => {
    mocks.patch.mockRejectedValue(new Error("disk full"));
    renderRules();
    fireEvent.change(pathInputs()[0], { target: { value: "~/elsewhere" } });
    fireEvent.click(saveButton());
    await waitFor(() => expect(mocks.toastError).toHaveBeenCalled());
    expect(pathInputs()[0]).toHaveValue("~/elsewhere");
    expect(saveButton()).toBeEnabled();
  });

  it("cannot add rules before a project exists", () => {
    mocks.settings.data = { profileDirectoryRules: [] };
    renderRules({ profiles: [] });
    expect(
      screen.getByRole("button", { name: /profiles\.directoryRules\.add/ }),
    ).toBeDisabled();
  });
});
