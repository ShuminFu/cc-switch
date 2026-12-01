/**
 * REF-19 safety net: for every preset of every app that uses the full
 * ProviderForm, select the preset, submit the form unchanged and snapshot what
 * reaches `onSubmit` (or the validation outcome when submit is refused).
 *
 * The payload is produced by the real submit path (validation, soft-issue
 * confirmation, settingsConfig selection, meta construction), so refactoring
 * ProviderForm into per-app adapters must leave every snapshot identical.
 */
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import type { ProviderFormValues } from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { http, HttpResponse } from "msw";
import { server } from "../../msw/server";
import { createTestQueryClient } from "../../utils/testQueryClient";

const toastError = vi.fn();
vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastError(...args),
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

// The selector is UI only: expose one button per entry so the test can pick
// presets by their stable entry id (`<app>-<index>`).
vi.mock("@/components/providers/forms/ProviderPresetSelector", () => ({
  ProviderPresetSelector: ({
    presetEntries,
    onPresetChange,
  }: {
    presetEntries: Array<{ id: string }>;
    onPresetChange: (id: string) => void;
  }) => (
    <div>
      {presetEntries.map((entry) => (
        <button
          key={entry.id}
          type="button"
          data-testid={`preset-${entry.id}`}
          onClick={() => onPresetChange(entry.id)}
        />
      ))}
    </div>
  ),
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    title,
    message,
    onConfirm,
  }: {
    isOpen: boolean;
    title: string;
    message: string;
    onConfirm: (checked: boolean) => void;
  }) =>
    isOpen ? (
      <button
        type="button"
        data-testid="confirm-dialog"
        data-title={title}
        data-message={message}
        onClick={() => onConfirm(false)}
      />
    ) : null,
}));

// CodeMirror needs layout APIs jsdom lacks; a textarea keeps the same value flow.
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
    id,
  }: {
    value: string;
    onChange: (value: string) => void;
    id?: string;
  }) => (
    <textarea
      id={id}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const SOFT_ISSUES_TITLE = "配置存在以下问题";

const APPS: Array<{ app: AppId; count: number; key?: string }> = [
  { app: "claude", count: providerPresets.filter((p) => !p.hidden).length },
  { app: "codex", count: codexProviderPresets.length },
  { app: "gemini", count: geminiProviderPresets.length },
  { app: "opencode", count: opencodeProviderPresets.length, key: "snap" },
  { app: "openclaw", count: openclawProviderPresets.length, key: "snap" },
  { app: "hermes", count: hermesProviderPresets.length, key: "snap" },
];

type Outcome =
  | { submitted: ProviderFormValues; softIssues?: string }
  | { rejected: unknown }
  | { notSubmitted: Array<string | null> };

async function submitPreset(
  app: AppId,
  entryId: string,
  providerKey?: string,
): Promise<Outcome> {
  const onSubmit = vi.fn();
  const view = render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderForm
        appId={app}
        submitLabel="submit"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />
    </QueryClientProvider>,
  );

  fireEvent.click(await screen.findByTestId(`preset-${entryId}`));

  if (providerKey !== undefined) {
    const keyInput = view.container.querySelector<HTMLInputElement>(
      `#${app}-key`,
    );
    if (keyInput) {
      await waitFor(() => expect(keyInput.disabled).toBe(false));
      fireEvent.change(keyInput, { target: { value: providerKey } });
    }
  }

  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "submit" }));
  });

  let softIssues: string | undefined;
  const settled = await waitFor(
    () => {
      if (onSubmit.mock.calls.length > 0 || toastError.mock.calls.length > 0)
        return;
      const dialog = screen
        .queryAllByTestId("confirm-dialog")
        .find((el) => el.getAttribute("data-title") === SOFT_ISSUES_TITLE);
      if (!dialog) throw new Error("waiting for submit outcome");
      // Confirm once: re-clicking on every DOM change could loop forever
      if (softIssues === undefined) {
        softIssues = dialog.getAttribute("data-message") ?? "";
        fireEvent.click(dialog);
      }
      throw new Error("waiting for confirmed submit");
    },
    { timeout: 1500 },
  ).then(
    () => true,
    () => false,
  );
  if (!settled) {
    // Submit never reached the handler: react-hook-form/zod refused the values
    const messages = Array.from(
      view.container.querySelectorAll('[id$="-form-item-message"]'),
    ).map((el) => el.textContent);
    view.unmount();
    return { notSubmitted: messages };
  }

  view.unmount();
  if (onSubmit.mock.calls.length > 0) {
    const submitted = onSubmit.mock.calls[0][0] as ProviderFormValues;
    return softIssues === undefined ? { submitted } : { submitted, softIssues };
  }
  return { rejected: toastError.mock.calls[0][0] };
}

describe("ProviderForm preset payloads (REF-19 safety net)", () => {
  beforeEach(() => {
    // Commands the shared MSW handlers do not cover: answer locally instead of
    // letting the request fall through to a (slow, failing) DNS lookup.
    server.use(
      http.post("http://tauri.local/get_common_config_snippet", () =>
        HttpResponse.json(null),
      ),
      http.post("http://tauri.local/auth_get_status", () =>
        HttpResponse.json({
          provider: "github_copilot",
          authenticated: false,
          default_account_id: null,
          migration_error: null,
          accounts: [],
        }),
      ),
      http.post("http://tauri.local/get_hermes_live_provider_ids", () =>
        HttpResponse.json([]),
      ),
    );
    vi.spyOn(Date, "now").mockReturnValue(1_700_000_000_000);
    // OMO keys are generated from a UUID on create
    vi.spyOn(crypto, "randomUUID").mockReturnValue(
      "00000000-0000-4000-8000-000000000000",
    );
    toastError.mockReset();
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  for (const { app, count, key } of APPS) {
    describe(app, () => {
      for (let index = 0; index < count; index++) {
        const entryId = `${app}-${index}`;
        // Selecting the OMO Slim preset never settles under jsdom (the render
        // loops inside the OMO field editor); its settingsConfig builder is
        // covered by buildSettingsConfig's table tests instead.
        const isOmoSlim =
          app === "opencode" &&
          opencodeProviderPresets[index].category === "omo-slim";
        (isOmoSlim ? it.skip : it)(entryId, async () => {
          const outcome = await submitPreset(app, entryId, key);
          // Snapshot what reaches the backend: undefined fields dropped, and the
          // settingsConfig JSON string parsed so the snapshot diffs by field.
          if ("submitted" in outcome) {
            const { settingsConfig, ...rest } = outcome.submitted;
            const submitted = JSON.parse(JSON.stringify(rest));
            expect({
              ...outcome,
              submitted: {
                ...submitted,
                settingsConfig: JSON.parse(settingsConfig),
              },
            }).toMatchSnapshot();
          } else {
            expect(outcome).toMatchSnapshot();
          }
        });
      }
    });
  }
});
