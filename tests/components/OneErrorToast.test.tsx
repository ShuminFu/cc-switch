import {
  act,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMutationCache } from "@/lib/query/mutationErrors";
import { RulesEditor } from "@/components/proxy/routing/RulesEditor";
import { TeamBundlesSection } from "@/components/settings/TeamBundlesSection";
import { useSessionDeletion } from "@/components/sessions/useSessionDeletion";
import type { TeamBundlePreview } from "@/lib/api/teamBundles";
import type { SessionMeta } from "@/types";
import { server } from "../msw/server";

const TAURI = "http://tauri.local";

/** A client with the app's global mutation error policy. */
const appClient = () =>
  new QueryClient({
    mutationCache: createMutationCache(),
    defaultOptions: { queries: { retry: false } },
  });

const fail = (command: string) =>
  server.use(
    http.post(
      `${TAURI}/${command}`,
      () => new HttpResponse(`${command} failed`, { status: 500 }),
    ),
  );

const preview: TeamBundlePreview = {
  keyId: "ABCD",
  publicKey: "pk",
  ownKey: true,
  trusted: true,
  unusualEnvKeys: [],
  bundle: {
    format: "cc-switch-team-bundle",
    version: 1,
    name: "team",
    createdAt: "2026-01-01T00:00:00Z",
    secretsIncluded: false,
    providers: [],
    mcpServers: [],
    prompts: [],
    routing: [],
  },
};

const session = {
  providerId: "claude",
  sessionId: "s1",
  sourcePath: "/sessions/s1.jsonl",
} as SessionMeta;

let rejections: unknown[] = [];
const onRejection = (reason: unknown) => rejections.push(reason);

beforeEach(() => {
  rejections = [];
  process.on("unhandledRejection", onRejection);
  vi.spyOn(console, "error").mockImplementation(() => {});
});

afterEach(() => {
  process.off("unhandledRejection", onRejection);
  vi.restoreAllMocks();
});

/** Lets any rejection nobody handled surface. */
const flushRejections = () =>
  new Promise((resolve) => setTimeout(resolve, 0));

const FLOWS: Array<[string, (client: QueryClient) => Promise<void>]> = [
  [
    "routing save",
    async (client) => {
      fail("set_app_routing_policy");
      render(
        <QueryClientProvider client={client}>
          <RulesEditor appType="claude" providers={[]} />
        </QueryClientProvider>,
      );
      await screen.findByText("routing.rules.empty");
      fireEvent.click(screen.getByRole("button", { name: "routing.save" }));
    },
  ],
  [
    "session delete",
    async (client) => {
      fail("delete_session");
      const { result } = renderHook(() => useSessionDeletion(() => {}), {
        wrapper: ({ children }: { children: ReactNode }) => (
          <QueryClientProvider client={client}>{children}</QueryClientProvider>
        ),
      });
      act(() => result.current.requestDelete([session]));
      await act(() => result.current.confirmDelete());
    },
  ],
  [
    "bundle import",
    async (client) => {
      server.use(
        http.post(`${TAURI}/preview_team_bundle`, () =>
          HttpResponse.json(preview),
        ),
      );
      fail("import_team_bundle");
      render(
        <QueryClientProvider client={client}>
          <TeamBundlesSection />
        </QueryClientProvider>,
      );
      fireEvent.click(
        screen.getByRole("button", { name: /teamBundles.openBundle/ }),
      );
      fireEvent.click(
        await screen.findByRole("button", { name: "teamBundles.import" }),
      );
    },
  ],
];

describe("one error toast per failed action (CCS-1025)", () => {
  it.each(FLOWS)("a failing %s", async (_name, run) => {
    const toastError = vi.spyOn(toast, "error");
    const client = appClient();
    await run(client);
    await waitFor(() => {
      expect(toastError).toHaveBeenCalled();
      expect(client.isMutating()).toBe(0);
    });
    // Everything has settled; a second toast or a stray rejection would be
    // here by now.
    await flushRejections();
    expect(rejections).toEqual([]);
    expect(toastError.mock.calls).toHaveLength(1);
  });
});
