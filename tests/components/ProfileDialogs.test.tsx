import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProfileManageDialog } from "@/components/profiles/ProfileManageDialog";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import type { Profile } from "@/lib/api/profiles";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

// cmdk scrolls the active item into view, which jsdom does not implement.
if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = vi.fn();
}

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

const WORK_PROFILE: Profile = {
  id: "work",
  name: "Work",
  payload: {
    providers: { claude: null, "claude-desktop": null, codex: null },
    mcp: { claude: null, "claude-desktop": null, codex: null },
    skills: { claude: null, "claude-desktop": null, codex: null },
    prompts: { claude: null, "claude-desktop": null, codex: null },
  },
};

const renderWithClient = (ui: ReactNode) => {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

describe("profile dialogs (CCS-276)", () => {
  beforeEach(() => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [WORK_PROFILE],
          currentIds: { claude: null, claudeDesktop: null, codex: null },
        }),
      ),
    );
  });

  it("Escape in the rename field cancels the rename and keeps the dialog open", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    renderWithClient(<ProfileManageDialog isOpen onClose={onClose} />);

    await user.click(await screen.findByTitle("profiles.rename"));
    const input = screen.getByDisplayValue("Work");
    expect(input).toHaveFocus();

    await user.keyboard("{Escape}");

    expect(screen.queryByDisplayValue("Work")).not.toBeInTheDocument();
    expect(
      screen.getByRole("dialog", { name: "profiles.manageTitle" }),
    ).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();

    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("Enter during a pending rename sends a single update", async () => {
    const user = userEvent.setup();
    const pending = deferred();
    const updates: unknown[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/update_profile`, async ({ request }) => {
        updates.push(await request.json());
        await pending.promise;
        return HttpResponse.json({ ...WORK_PROFILE, name: "Home" });
      }),
    );
    renderWithClient(<ProfileManageDialog isOpen onClose={() => {}} />);

    await user.click(await screen.findByTitle("profiles.rename"));
    const input = screen.getByDisplayValue("Work");
    await user.clear(input);
    await user.type(input, "Home");

    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.keyDown(input, { key: "Enter" });
    await user.click(screen.getByTitle("common.confirm"));

    await waitFor(() => expect(updates).toHaveLength(1));
    pending.resolve();
    await waitFor(() =>
      expect(screen.queryByDisplayValue("Home")).not.toBeInTheDocument(),
    );
    expect(updates).toEqual([
      expect.objectContaining({ id: "work", name: "Home" }),
    ]);
  });

  it("Enter twice quickly in the create dialog makes a single create_profile call", async () => {
    const user = userEvent.setup();
    const pending = deferred();
    const creates: unknown[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/create_profile`, async ({ request }) => {
        creates.push(await request.json());
        await pending.promise;
        return HttpResponse.json({ ...WORK_PROFILE, id: "new", name: "New" });
      }),
    );
    renderWithClient(<ProfileSwitcher activeApp="claude" />);

    await user.click(await screen.findByRole("combobox"));
    await user.click(await screen.findByText("profiles.createFromCurrent"));
    const input = await screen.findByPlaceholderText(
      "profiles.namePlaceholder",
    );
    await user.type(input, "New");

    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => expect(creates).toHaveLength(1));
    pending.resolve();
    await waitFor(() =>
      expect(
        screen.queryByPlaceholderText("profiles.namePlaceholder"),
      ).not.toBeInTheDocument(),
    );
    expect(creates).toEqual([
      expect.objectContaining({ name: "New", scope: "claude" }),
    ]);
  });
});

describe("profile name inputs ignore IME Enter (CCS-277)", () => {
  const imeEnters = (input: HTMLElement) => {
    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
  };

  beforeEach(() => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [WORK_PROFILE],
          currentIds: { claude: null, claudeDesktop: null, codex: null },
        }),
      ),
    );
  });

  it("create: only a plain Enter creates the profile", async () => {
    const user = userEvent.setup();
    const creates: unknown[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/create_profile`, async ({ request }) => {
        creates.push(await request.json());
        return HttpResponse.json({ ...WORK_PROFILE, id: "new", name: "新" });
      }),
    );
    renderWithClient(<ProfileSwitcher activeApp="claude" />);
    await user.click(await screen.findByRole("combobox"));
    await user.click(await screen.findByText("profiles.createFromCurrent"));
    const input = await screen.findByPlaceholderText(
      "profiles.namePlaceholder",
    );
    fireEvent.change(input, { target: { value: "新しい" } });

    imeEnters(input);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(creates).toEqual([]);

    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(creates).toHaveLength(1));
  });

  it("rename: only a plain Enter saves the new name", async () => {
    const user = userEvent.setup();
    const updates: unknown[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/update_profile`, async ({ request }) => {
        updates.push(await request.json());
        return HttpResponse.json({ ...WORK_PROFILE, name: "仕事" });
      }),
    );
    renderWithClient(<ProfileManageDialog isOpen onClose={() => {}} />);
    await user.click(await screen.findByTitle("profiles.rename"));
    const input = screen.getByDisplayValue("Work");
    fireEvent.change(input, { target: { value: "仕事" } });

    imeEnters(input);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(updates).toEqual([]);
    expect(input).toBeInTheDocument();

    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(updates).toHaveLength(1));
  });
});
