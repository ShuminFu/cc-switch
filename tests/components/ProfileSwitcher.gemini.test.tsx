import fs from "node:fs";
import path from "node:path";
import type { ReactNode } from "react";
import {
  act,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import {
  APP_PROFILE_SCOPE,
  hasScopeSnapshot,
  scopeApps,
} from "@/components/profiles/scope";
import type {
  PerApp,
  Profile,
  ProfileScope,
  ProfilesResponse,
} from "@/lib/api/profiles";
import { useApplyProfileMutation } from "@/lib/query/profiles";
import { server } from "../msw/server";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
  },
}));

const TAURI = "http://tauri.local";

// Adding a member to `ProfileScope` fails `pnpm typecheck` until it is listed here.
const PROFILE_SCOPES = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
} satisfies Record<ProfileScope, true>;

const emptySlots = <T,>(value: T): PerApp<T> => ({
  claude: value,
  "claude-desktop": value,
  codex: value,
  gemini: value,
});

const geminiProfile: Profile = {
  id: "gemini-project",
  name: "Gemini Project",
  payload: {
    providers: { ...emptySlots<string | null>(null), gemini: "g1" },
    mcp: { ...emptySlots<string[] | null>(null), gemini: ["m1"] },
    skills: { ...emptySlots<string[] | null>(null), gemini: [] },
    prompts: { ...emptySlots<string | null>(null), gemini: "gp1" },
  },
};

const createClient = () =>
  new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });

const withClient = (client: QueryClient) =>
  function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
  };

describe("Gemini project scope", () => {
  it("maps the Gemini tab to the gemini scope and its apps", () => {
    expect(APP_PROFILE_SCOPE.gemini).toBe("gemini");
    expect(scopeApps("gemini")).toEqual(["gemini"]);
    expect(scopeApps("claude")).toEqual(["claude"]);
    expect(APP_PROFILE_SCOPE.opencode).toBeUndefined();
  });

  it("hasScopeSnapshot only reports the captured scope", () => {
    expect(hasScopeSnapshot(geminiProfile, "gemini")).toBe(true);
    expect(hasScopeSnapshot(geminiProfile, "claude")).toBe(false);
    expect(hasScopeSnapshot(geminiProfile, "codex")).toBe(false);
    expect(hasScopeSnapshot(geminiProfile, "claude-desktop")).toBe(false);

    const legacyClaude: Profile = {
      id: "legacy",
      name: "Legacy",
      payload: {
        // A 3.17/3.18 profile reaches the frontend with `gemini: null`.
        providers: { ...emptySlots<string | null>(null), claude: "p1" },
        mcp: emptySlots<string[] | null>(null),
        skills: emptySlots<string[] | null>(null),
        prompts: emptySlots<string | null>(null),
      },
    };
    expect(hasScopeSnapshot(legacyClaude, "gemini")).toBe(false);
    expect(hasScopeSnapshot(legacyClaude, "claude")).toBe(true);
  });

  it("renders the project switcher on the Gemini tab with its current project", async () => {
    const response: ProfilesResponse = {
      profiles: [geminiProfile],
      currentIds: {
        claude: null,
        claudeDesktop: null,
        codex: null,
        gemini: geminiProfile.id,
      },
    };
    server.use(
      http.post(`${TAURI}/list_profiles`, () => HttpResponse.json(response)),
    );

    render(<ProfileSwitcher activeApp="gemini" />, {
      wrapper: withClient(createClient()),
    });

    const trigger = screen.getByRole("combobox");
    expect(trigger).toHaveAttribute("title", "profiles.switcherTooltip.gemini");
    await waitFor(() => expect(trigger).toHaveTextContent("Gemini Project"));
  });

  it("renders nothing on tabs without a project scope", () => {
    const { container } = render(<ProfileSwitcher activeApp="opencode" />, {
      wrapper: withClient(createClient()),
    });
    expect(container).toBeEmptyDOMElement();
  });

  it("applying a gemini project refreshes only the Gemini provider list", async () => {
    const applied: Array<{ id: string; scope: string }> = [];
    server.use(
      http.post(`${TAURI}/apply_profile`, async ({ request }) => {
        applied.push((await request.json()) as { id: string; scope: string });
        return HttpResponse.json([]);
      }),
    );
    const client = createClient();
    const invalidateSpy = vi.spyOn(client, "invalidateQueries");

    const { result } = renderHook(() => useApplyProfileMutation(), {
      wrapper: withClient(client),
    });

    await act(async () => {
      await result.current.mutateAsync({
        id: "gemini-project",
        scope: "gemini",
      });
    });

    expect(applied).toEqual([{ id: "gemini-project", scope: "gemini" }]);
    const providerKeys = invalidateSpy.mock.calls
      .map(([filters]) => filters?.queryKey)
      .filter((key) => Array.isArray(key) && key[0] === "providers");
    expect(providerKeys).toEqual([["providers", "gemini"]]);
  });
});

describe("profile scope i18n keys", () => {
  const LOCALES = ["en", "zh", "zh-TW", "ja"] as const;
  const localesDir = path.resolve(__dirname, "../../src/i18n/locales");

  it.each(LOCALES)(
    "%s has a switcher tooltip and create description per scope",
    (locale) => {
      const messages = JSON.parse(
        fs.readFileSync(path.join(localesDir, `${locale}.json`), "utf8"),
      ) as {
        profiles: {
          switcherTooltip: Record<string, unknown>;
          createDescription: Record<string, unknown>;
        };
      };
      for (const scope of Object.keys(PROFILE_SCOPES)) {
        expect(typeof messages.profiles.switcherTooltip[scope]).toBe("string");
        expect(typeof messages.profiles.createDescription[scope]).toBe(
          "string",
        );
      }
    },
  );
});
