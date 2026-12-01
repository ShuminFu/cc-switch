import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { PermissionPresetsSection } from "@/components/agentConfig/PermissionPresetsSection";
import { HooksSection } from "@/components/agentConfig/HooksSection";
import { CodexProfilesSection } from "@/components/agentConfig/CodexProfilesSection";
import { ResumeWithProviderMenu } from "@/components/sessions/ResumeWithProviderMenu";
import {
  formatVariables,
  parseVariables,
} from "@/components/prompts/PromptVariablesDialog";
import type { PresetStatus } from "@/lib/api/agentConfig";
import type { SessionMeta } from "@/types";
import { server } from "../msw/server";

const status: PresetStatus = {
  presets: [
    {
      id: "read-only-review",
      claude: { allow: ["Read"], deny: ["Edit"], ask: [] },
      codexApprovalPolicy: "on-request",
      codexSandboxMode: "read-only",
    },
  ],
  projects: [],
};

describe("AG-08 permission presets", () => {
  it("shows the permission diff before anything is written", async () => {
    const writes: unknown[] = [];
    const previews: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_permission_presets", () =>
        HttpResponse.json(status),
      ),
      http.post(
        "http://tauri.local/preview_permission_preset",
        async ({ request }) => {
          previews.push(await request.json());
          return HttpResponse.json({
            app: "claude",
            providerId: "read-only-review",
            proxyManaged: false,
            files: [
              {
                path: "/home/u/.claude/settings.json",
                before: '{\n  "env": {}\n}',
                after:
                  '{\n  "env": {},\n  "permissions": {\n    "deny": [\n      "Edit"\n    ]\n  }\n}',
              },
            ],
          });
        },
      ),
      http.post(
        "http://tauri.local/set_permission_preset",
        async ({ request }) => {
          writes.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );
    render(<PermissionPresetsSection app="claude" />);
    fireEvent.click(
      await screen.findByRole("button", {
        name: "agentConfig.presets.applyGlobal",
      }),
    );
    expect(
      await screen.findByText("/home/u/.claude/settings.json"),
    ).toBeInTheDocument();
    expect(screen.getByText(/"Edit"/)).toBeInTheDocument();
    expect(previews).toEqual([
      { app: "claude", presetId: "read-only-review", projectDir: null },
    ]);
    expect(writes).toEqual([]);

    fireEvent.click(screen.getByRole("button", { name: "ux.review.apply" }));
    await waitFor(() =>
      expect(writes).toEqual([
        { app: "claude", presetId: "read-only-review", projectDir: null },
      ]),
    );
  });

  it("offers project presets only for Claude Code", async () => {
    server.use(
      http.post("http://tauri.local/get_permission_presets", () =>
        HttpResponse.json(status),
      ),
    );
    render(<PermissionPresetsSection app="codex" />);
    expect(
      await screen.findByText(/approval_policy = on-request/),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", {
        name: "agentConfig.presets.applyProject",
      }),
    ).not.toBeInTheDocument();
  });
});

describe("AG-05 hooks section", () => {
  it("lists managed and hand-written hooks and toggles one", async () => {
    const toggles: unknown[] = [];
    const adopted: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_claude_hooks", () =>
        HttpResponse.json({
          events: ["PreToolUse", "Stop"],
          managed: [
            {
              id: "h1",
              event: "PreToolUse",
              matcher: "Bash",
              command: "guard.sh",
              enabled: true,
            },
          ],
          unmanaged: [{ event: "Stop", command: "say done" }],
          settingsPath: "/home/u/.claude/settings.json",
        }),
      ),
      http.post(
        "http://tauri.local/set_claude_hook_enabled",
        async ({ request }) => {
          toggles.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
      http.post("http://tauri.local/adopt_claude_hook", async ({ request }) => {
        adopted.push(await request.json());
        return HttpResponse.json({
          id: "h2",
          event: "Stop",
          command: "say done",
          enabled: true,
        });
      }),
    );
    render(<HooksSection />);
    expect(await screen.findByText("guard.sh")).toBeInTheDocument();
    expect(screen.getByText("say done")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("switch", { name: "agentConfig.hooks.enabled" }),
    );
    await waitFor(() =>
      expect(toggles).toEqual([{ id: "h1", enabled: false }]),
    );
    fireEvent.click(
      screen.getByRole("button", { name: /agentConfig.hooks.adopt/ }),
    );
    await waitFor(() =>
      expect(adopted).toEqual([
        { hook: { event: "Stop", command: "say done" } },
      ]),
    );
  });
});

describe("AG-04 Codex profiles", () => {
  it("exposes a provider as a profile", async () => {
    const calls: unknown[] = [];
    server.use(
      http.post("http://tauri.local/list_codex_profiles", () =>
        HttpResponse.json([
          {
            providerId: "beta",
            providerName: "Beta",
            profileName: "cc-beta",
            exposed: false,
            envKey: "CC_SWITCH_BETA_API_KEY",
          },
        ]),
      ),
      http.post(
        "http://tauri.local/set_codex_profile_exposed",
        async ({ request }) => {
          calls.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );
    render(<CodexProfilesSection />);
    expect(
      await screen.findByText("codex --profile cc-beta"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("switch"));
    await waitFor(() =>
      expect(calls).toEqual([{ providerId: "beta", exposed: true }]),
    );
  });
});

describe("AG-09 resume with a provider", () => {
  const session: SessionMeta = {
    providerId: "codex",
    sessionId: "s1",
    resumeCommand: "codex resume s1",
    projectDir: "/work/app",
  } as SessionMeta;

  it("launches the resume command with the chosen provider", async () => {
    const launches: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_providers", () =>
        HttpResponse.json({
          a: { id: "a", name: "Alpha", settingsConfig: {} },
          b: { id: "b", name: "Beta", settingsConfig: {} },
        }),
      ),
      http.post(
        "http://tauri.local/launch_session_with_provider",
        async ({ request }) => {
          launches.push(await request.json());
          return HttpResponse.json(true);
        },
      ),
    );
    const user = userEvent.setup();
    render(<ResumeWithProviderMenu session={session} />);
    await user.click(
      screen.getByRole("button", {
        name: "sessionManager.resumeWithProvider.title",
      }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Beta" }));
    await waitFor(() =>
      expect(launches).toEqual([
        {
          app: "codex",
          providerId: "b",
          command: "codex resume s1",
          cwd: "/work/app",
        },
      ]),
    );
  });

  it("is hidden for apps that cannot resume unswitched", () => {
    const { container } = render(
      <ResumeWithProviderMenu
        session={{ ...session, providerId: "opencode" } as SessionMeta}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });
});

describe("CA-13 variables editor", () => {
  it("parses name = value lines", () => {
    expect(parseVariables("team = Core\n# note\nbad line\nlang=Rust ")).toEqual(
      { team: "Core", lang: "Rust" },
    );
    expect(formatVariables({ a: "1", b: "2" })).toBe("a = 1\nb = 2");
  });
});
