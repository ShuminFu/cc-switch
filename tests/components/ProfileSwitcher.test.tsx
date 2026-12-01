// QA-09: project profile switcher — apply, clear, create and manage.
import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Profile, ProfilesResponse } from "@/lib/api/profiles";
import type { AppId } from "@/lib/api/types";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const { toastMock } = vi.hoisted(() => ({
  toastMock: { success: vi.fn(), error: vi.fn(), warning: vi.fn() },
}));
vi.mock("sonner", () => ({ toast: toastMock }));

const TAURI = "http://tauri.local";
const empty = { claude: null, "claude-desktop": null, codex: null };
const profile = (
  id: string,
  name: string,
  claudeProvider: string | null,
): Profile => ({
  id,
  name,
  payload: {
    providers: { ...empty, claude: claudeProvider },
    mcp: { ...empty },
    skills: { ...empty },
    prompts: { ...empty },
  },
});

let state: ProfilesResponse;
let calls: Array<{ cmd: string; body: Record<string, unknown> }>;
let applyResult: unknown;

beforeEach(() => {
  Element.prototype.scrollIntoView ??= vi.fn();
  state = {
    profiles: [
      profile("work", "Work", "relay-a"),
      profile("oss", "Open source", null),
    ],
    currentIds: { claude: "work", claudeDesktop: null, codex: null },
  };
  calls = [];
  applyResult = [];
  const record = (
    cmd: string,
    run: (body: Record<string, unknown>) => unknown,
  ) =>
    http.post(`${TAURI}/${cmd}`, async ({ request }) => {
      const body = (await request.json()) as Record<string, unknown>;
      calls.push({ cmd, body });
      const out = run(body);
      return out instanceof Response ? out : HttpResponse.json(out ?? null);
    });
  server.use(
    record("list_profiles", () => state),
    record("apply_profile", ({ id, scope }) => {
      if (applyResult instanceof Response) return applyResult;
      if (scope === "claude") state.currentIds.claude = id as string;
      return applyResult;
    }),
    record("clear_current_profile", () => {
      state.currentIds.claude = null;
    }),
    record("create_profile", ({ name }) => {
      const created = profile("new", name as string, "relay-b");
      state.profiles.push(created);
      return created;
    }),
  );
});

const called = (cmd: string) => calls.filter((c) => c.cmd === cmd);

function renderSwitcher(activeApp: AppId = "claude") {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProfileSwitcher activeApp={activeApp} />
    </QueryClientProvider>,
  );
}

async function openMenu(user: ReturnType<typeof userEvent.setup>) {
  const trigger = await screen.findByRole("button", {
    name: /Work|profiles\.none/,
  });
  await user.click(trigger);
  return screen.findByRole("listbox");
}

describe("ProfileSwitcher (QA-09)", () => {
  it("renders nothing for apps without profile support", () => {
    const { container } = renderSwitcher("gemini");
    expect(container).toBeEmptyDOMElement();
  });

  it("shows the current profile and marks profiles without a snapshot", async () => {
    const user = userEvent.setup();
    renderSwitcher();
    expect(await screen.findByRole("button", { name: /Work/ })).toHaveAttribute(
      "title",
      "profiles.switcherTooltip.claude",
    );

    const list = await openMenu(user);
    expect(
      within(list).getByRole("option", { name: /Open source/ }),
    ).toHaveTextContent("profiles.noSnapshotForScope");
    expect(
      within(list).getByRole("option", { name: /^Work$/ }),
    ).not.toHaveTextContent("profiles.noSnapshotForScope");
  });

  it("applies another profile to the active app's group", async () => {
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(within(list).getByRole("option", { name: /Open source/ }));

    await waitFor(() =>
      expect(called("apply_profile")[0]?.body).toEqual({
        id: "oss",
        scope: "claude",
      }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith("profiles.applySuccess", {
        closeButton: true,
      }),
    );
    expect(
      await screen.findByRole("button", { name: /Open source/ }),
    ).toBeInTheDocument();
  });

  it("scopes the apply to Codex on the Codex tab", async () => {
    const user = userEvent.setup();
    renderSwitcher("codex");
    await user.click(
      await screen.findByRole("button", { name: /profiles\.none/ }),
    );
    const list = await screen.findByRole("listbox");
    await user.click(within(list).getByRole("option", { name: /^Work/ }));
    await waitFor(() =>
      expect(called("apply_profile")[0]?.body).toEqual({
        id: "work",
        scope: "codex",
      }),
    );
  });

  it("does not re-apply the current profile", async () => {
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(within(list).getByRole("option", { name: /^Work$/ }));
    await waitFor(() =>
      expect(screen.queryByRole("listbox")).not.toBeInTheDocument(),
    );
    expect(called("apply_profile")).toHaveLength(0);
  });

  it("surfaces partial-apply warnings", async () => {
    applyResult = ["skill x missing", "mcp y failed"];
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(within(list).getByRole("option", { name: /Open source/ }));
    await waitFor(() =>
      expect(toastMock.warning).toHaveBeenCalledWith(
        "profiles.applyWarnings",
        expect.objectContaining({ duration: 10000 }),
      ),
    );
  });

  it("reports a failed apply and keeps the current profile", async () => {
    applyResult = new HttpResponse("provider missing", { status: 500 });
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(within(list).getByRole("option", { name: /Open source/ }));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("profiles.applyFailed", {
        closeButton: true,
      }),
    );
    expect(screen.getByRole("button", { name: /Work/ })).toBeInTheDocument();
  });

  it("clears the current profile without touching config", async () => {
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(
      within(list).getByRole("option", { name: "profiles.none" }),
    );
    await waitFor(() =>
      expect(called("clear_current_profile")[0]?.body).toEqual({
        scope: "claude",
      }),
    );
    expect(called("apply_profile")).toHaveLength(0);
    expect(
      await screen.findByRole("button", { name: /profiles\.none/ }),
    ).toBeInTheDocument();
  });

  it("creates a profile from the current state", async () => {
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(
      within(list).getByRole("option", { name: "profiles.createFromCurrent" }),
    );

    const dialog = await screen.findByRole("dialog");
    const confirm = within(dialog).getByRole("button", {
      name: "common.confirm",
    });
    expect(confirm).toBeDisabled();
    const input = within(dialog).getByPlaceholderText(
      "profiles.namePlaceholder",
    );
    await user.type(input, "  Client X  {Enter}");

    await waitFor(() =>
      expect(called("create_profile")[0]?.body).toEqual({
        name: "Client X",
        scope: "claude",
      }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(toastMock.success).toHaveBeenCalledWith("profiles.createSuccess", {
      closeButton: true,
    });
  });

  it("cancels profile creation", async () => {
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(
      within(list).getByRole("option", { name: "profiles.createFromCurrent" }),
    );
    const dialog = await screen.findByRole("dialog");
    await user.type(
      within(dialog).getByPlaceholderText("profiles.namePlaceholder"),
      "draft",
    );
    await user.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(called("create_profile")).toHaveLength(0);
  });

  it("opens the manage dialog", async () => {
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    await user.click(
      within(list).getByRole("option", { name: "profiles.manage" }),
    );
    expect(
      await screen.findByRole("dialog", { name: "profiles.manageTitle" }),
    ).toBeInTheDocument();
  });

  it("offers only creation when there are no profiles", async () => {
    state = {
      profiles: [],
      currentIds: { claude: null, claudeDesktop: null, codex: null },
    };
    const user = userEvent.setup();
    renderSwitcher();
    const list = await openMenu(user);
    // Only the create entry is offered.
    expect(
      within(list)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual(["profiles.createFromCurrent"]);
    expect(
      within(list).queryByRole("option", { name: "profiles.manage" }),
    ).not.toBeInTheDocument();
    expect(
      within(list).queryByRole("option", { name: "profiles.none" }),
    ).not.toBeInTheDocument();
  });
});
