import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { afterAll, afterEach, beforeAll, expect, vi, type Mock } from "vitest";
import {
  ProviderForm,
  type ProviderFormProps,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";
import { server } from "../../msw/server";
import { getLiveProviderIds, setSettings } from "../../msw/state";
import { createTestQueryClient } from "../../utils/testQueryClient";

/**
 * Shared harness for rendering the real ProviderForm and inspecting the
 * payload it hands to `onSubmit`.
 *
 * `vi.mock` is hoisted per test file, so module mocks have to be declared by
 * each test file. Every ProviderForm test should at least replace the
 * CodeMirror editor:
 *
 *   vi.mock("@/components/JsonEditor", () => import("./helpers/jsonEditorMock"));
 */

const TAURI_ENDPOINT = "http://tauri.local";

export const SUBMIT_LABEL = "submit";

/** How long the mocked backend must stay silent before the form counts as idle. */
const QUIET_MS = 50;

export interface TauriInvocation {
  command: string;
  args: Record<string, unknown>;
}

interface HandlerTracker {
  testName: string | undefined;
  invocations: TauriInvocation[];
  pending: number;
  lastActivity: number;
}

let tracker: HandlerTracker | null = null;

const readJsonBody = async (
  request: Request,
): Promise<Record<string, unknown>> => {
  try {
    const text = await request.text();
    return text ? (JSON.parse(text) as Record<string, unknown>) : {};
  } catch {
    return {};
  }
};

/**
 * Registers deterministic MSW handlers for the Tauri commands ProviderForm and
 * its hooks trigger that the global handlers in tests/msw/handlers.ts do not
 * cover. Without them the mocked `invoke` falls through to a real fetch of
 * http://tauri.local and rejects.
 *
 * `renderProviderForm` calls this automatically when the current test has not
 * done so yet; call it explicitly first when a test needs to layer its own
 * `server.use(...)` overrides on top (later `server.use` calls win).
 * `server.resetHandlers()` in setupTests drops everything after each test.
 *
 * Returns the invocations recorded by these handlers, in call order.
 */
export function registerProviderFormHandlers(): TauriInvocation[] {
  const state: HandlerTracker = {
    testName: expect.getState().currentTestName,
    invocations: [],
    pending: 0,
    lastActivity: Date.now(),
  };
  tracker = state;

  const command = (
    name: string,
    respond: (args: Record<string, unknown>) => unknown,
  ) =>
    http.post(`${TAURI_ENDPOINT}/${name}`, async ({ request }) => {
      state.pending += 1;
      state.lastActivity = Date.now();
      try {
        const args = await readJsonBody(request);
        state.invocations.push({ command: name, args });
        return HttpResponse.json((respond(args) ?? null) as never);
      } finally {
        state.pending -= 1;
        state.lastActivity = Date.now();
      }
    });

  server.use(
    // Common config snippets (Claude JSON / Codex TOML / Gemini env). The
    // Codex and Gemini hooks load theirs for every app, not only their own.
    command("get_common_config_snippet", () => null),
    command("set_common_config_snippet", () => null),
    command("update_toml_common_config_snippet", (args) =>
      typeof args.configToml === "string" ? args.configToml : "",
    ),
    command("extract_common_config_snippet", () => ""),

    // Live-config provider ids (opencode / openclaw are covered globally).
    // Reads the shared state so setLiveProviderIds("hermes", ...) works too.
    command("get_hermes_live_provider_ids", () => getLiveProviderIds("hermes")),

    // Managed OAuth accounts (GitHub Copilot / Codex OAuth), signed out
    command("auth_get_status", (args) => ({
      provider: args.authProvider ?? "github_copilot",
      authenticated: false,
      default_account_id: null,
      migration_error: null,
      accounts: [],
    })),
    command("auth_list_accounts", () => []),
  );

  return state.invocations;
}

/**
 * Makes every test in the calling file fail when a request reaches MSW
 * without a matching handler (setupTests only warns), i.e. when a Tauri
 * command would fall through to a real fetch. Call once at file top level.
 */
export function failOnUnhandledRequests(): void {
  const unhandled: string[] = [];
  const listener = ({ request }: { request: Request }) => {
    unhandled.push(`${request.method} ${request.url}`);
  };

  beforeAll(() => {
    server.events.on("request:unhandled", listener);
  });
  afterEach(() => {
    const leaked = unhandled.splice(0);
    expect(leaked, "requests without an MSW handler").toEqual([]);
  });
  afterAll(() => {
    server.events.removeListener("request:unhandled", listener);
  });
}

export interface RenderProviderFormOptions {
  appId: AppId;
  providerId?: string;
  initialData?: ProviderFormProps["initialData"];
  isProxyTakeover?: boolean;
  /**
   * Pre-confirm the one-time "common config" notice dialog so it does not
   * cover the form. Defaults to true.
   */
  commonConfigConfirmed?: boolean;
}

export interface RenderProviderFormResult extends ReturnType<typeof render> {
  onSubmit: Mock<(values: ProviderFormValues) => void>;
  onCancel: Mock<() => void>;
  user: ReturnType<typeof userEvent.setup>;
  queryClient: QueryClient;
  /** Invocations recorded by the ProviderForm handlers for this test. */
  invocations: TauriInvocation[];
  /**
   * Resolves once the mount-time loads (settings, providers, live ids, auth
   * status, common config snippets) have finished and their state updates
   * were applied. Interact with the form only after this.
   */
  waitForReady: () => Promise<void>;
}

export function renderProviderForm({
  appId,
  providerId,
  initialData,
  isProxyTakeover,
  commonConfigConfirmed = true,
}: RenderProviderFormOptions): RenderProviderFormResult {
  if (!tracker || tracker.testName !== expect.getState().currentTestName) {
    registerProviderFormHandlers();
  }
  const state = tracker!;

  if (commonConfigConfirmed) {
    setSettings({ commonConfigConfirmed: true });
  }

  const onSubmit = vi.fn<(values: ProviderFormValues) => void>();
  const onCancel = vi.fn<() => void>();
  const user = userEvent.setup();
  const queryClient = createTestQueryClient();

  state.lastActivity = Date.now();
  const view = render(
    <QueryClientProvider client={queryClient}>
      <ProviderForm
        appId={appId}
        providerId={providerId}
        initialData={initialData}
        isProxyTakeover={isProxyTakeover}
        submitLabel={SUBMIT_LABEL}
        showButtons
        onSubmit={onSubmit}
        onCancel={onCancel}
      />
    </QueryClientProvider>,
  );

  const waitForReady = () =>
    waitFor(
      () => {
        if (
          queryClient.isFetching() > 0 ||
          state.pending > 0 ||
          Date.now() - state.lastActivity < QUIET_MS
        ) {
          throw new Error("ProviderForm is still loading");
        }
      },
      { timeout: 3000 },
    );

  return {
    ...view,
    onSubmit,
    onCancel,
    user,
    queryClient,
    invocations: state.invocations,
    waitForReady,
  };
}

/** Returns the element with the given DOM id inside the rendered form. */
export function byId<T extends HTMLElement = HTMLInputElement>(
  container: HTMLElement,
  id: string,
): T {
  const element = container.querySelector<T>(`[id="${id}"]`);
  if (!element) {
    throw new Error(`No element with id "${id}"`);
  }
  return element;
}

/** The provider name input rendered by BasicFormFields. */
export function nameInput(container: HTMLElement): HTMLInputElement {
  const input = container.querySelector<HTMLInputElement>('input[name="name"]');
  if (!input) {
    throw new Error("Provider name input not found");
  }
  return input;
}

/** Sets a controlled input / textarea value with a single change event. */
export function changeValue(element: HTMLElement, value: string): void {
  fireEvent.change(element, { target: { value } });
}

/** Clicks the form's submit button. */
export async function clickSubmit(
  user: ReturnType<typeof userEvent.setup>,
): Promise<void> {
  await user.click(screen.getByRole("button", { name: SUBMIT_LABEL }));
}

/**
 * Accepts the soft-validation ConfirmDialog ("save anyway") that ProviderForm
 * opens when only non-blocking issues (empty name / key / endpoint) remain.
 */
export async function confirmSoftIssues(
  user: ReturnType<typeof userEvent.setup>,
): Promise<void> {
  const dialog = await screen.findByRole("dialog");
  await user.click(
    within(dialog).getByRole("button", {
      name: /providerForm\.softValidation\.saveAnyway|仍要保存/,
    }),
  );
}

/**
 * Waits for exactly one onSubmit call and returns its payload together with
 * the parsed settingsConfig.
 */
export async function getSubmittedPayload(
  onSubmit: RenderProviderFormResult["onSubmit"],
): Promise<{
  payload: ProviderFormValues;
  settings: Record<string, any>;
}> {
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  const payload = onSubmit.mock.calls[0][0];
  return {
    payload,
    settings: JSON.parse(payload.settingsConfig) as Record<string, any>,
  };
}
