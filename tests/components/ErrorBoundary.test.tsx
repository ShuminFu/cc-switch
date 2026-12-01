import { useState } from "react";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { server } from "../msw/server";
import {
  buildDiagnostics,
  clearIpcCalls,
  recordIpcCall,
  redactSecrets,
} from "@/lib/diagnostics";

vi.mock("@/components/prompts/PromptPanel", () => ({
  default: () => {
    throw new Error("prompt panel exploded");
  },
}));

import { AppViewRouter } from "@/components/app/AppViewRouter";
import type { View } from "@/components/app/types";

function Boom(): JSX.Element {
  throw new Error("boom");
}

describe("ErrorBoundary (CCS-526)", () => {
  let consoleError: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    // React logs caught render errors; keep the output clean.
    consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
  });
  afterEach(() => {
    consoleError.mockRestore();
  });

  it("shows the fallback for a throwing view while the rest of the app keeps working", () => {
    function Shell() {
      const [count, setCount] = useState(0);
      return (
        <div>
          <button onClick={() => setCount((c) => c + 1)}>nav {count}</button>
          <ErrorBoundary scope="view" name="broken">
            <Boom />
          </ErrorBoundary>
        </div>
      );
    }
    render(<Shell />);

    expect(screen.getByRole("alert")).toHaveTextContent("boom");
    expect(screen.getByText("errorBoundary.reloadView")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "nav 0" }));
    expect(screen.getByRole("button", { name: "nav 1" })).toBeInTheDocument();
  });

  it("isolates a throwing page in AppViewRouter and recovers on navigation", async () => {
    const props = {
      setCurrentView: vi.fn(),
      sharedFeatureApp: "claude" as const,
      settingsDefaultTab: "general",
      panelRefs: {
        promptPanelRef: { current: null },
        mcpPanelRef: { current: null },
        skillsPageRef: { current: null },
        unifiedSkillsPanelRef: { current: null },
      },
      handleImportSuccess: async () => {},
      handleOpenSkillsDiscovery: () => {},
      setSkillsDiscoverySource: () => {},
      providerList: <div>provider list</div>,
    };
    const { rerender } = render(
      <AppViewRouter {...props} currentView={"prompts" as View} />,
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "prompt panel exploded",
    );

    rerender(<AppViewRouter {...props} currentView={"providers" as View} />);
    await waitFor(() =>
      expect(screen.getByText("provider list")).toBeInTheDocument(),
    );
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("copies diagnostics without secrets", async () => {
    clearIpcCalls();
    recordIpcCall("get_providers", true, 3);
    recordIpcCall("update_provider", false, 12);
    const writeText = vi.fn();
    server.use(
      http.post(
        "http://tauri.local/copy_text_to_clipboard",
        async ({ request }) => {
          const { text } = (await request.json()) as { text: string };
          writeText(text);
          return HttpResponse.json(null);
        },
      ),
    );

    function Leaky(): JSX.Element {
      throw new Error(
        'save failed: {"apiKey":"sk-ant-api03-SECRETSECRETSECRET","token":"abcd1234efgh"} Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N',
      );
    }
    render(
      <ErrorBoundary scope="view" name="providers">
        <Leaky />
      </ErrorBoundary>,
    );

    fireEvent.click(screen.getByText("errorBoundary.copyDiagnostics"));
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    const copied = writeText.mock.calls[0][0] as string;

    expect(copied).toContain("Scope: view:providers");
    expect(copied).toContain("get_providers ok");
    expect(copied).toContain("update_provider error");
    expect(copied).toContain("save failed");
    expect(copied).not.toContain("SECRETSECRETSECRET");
    expect(copied).not.toContain("abcd1234efgh");
    expect(copied).not.toContain("eyJhbGciOiJIUzI1NiJ9");
  });
});

describe("diagnostics redaction (CCS-526)", () => {
  it("redacts common secret shapes", () => {
    const text = [
      "sk-proj-1234567890abcdef",
      "ghp_abcdefghijklmnopqrstuvwxyz012345",
      "password=hunter22",
      "https://user:pa55word@example.com/x",
      "AKIAABCDEFGHIJKLMNOP",
    ].join(" ");
    const out = redactSecrets(text);
    expect(out).not.toMatch(
      /1234567890abcdef|abcdefghijklmnop|hunter22|pa55word|AKIAABCDEFGHIJKLMNOP/,
    );
  });

  it("never records IPC arguments", () => {
    clearIpcCalls();
    recordIpcCall("save_settings", true, 1);
    const report = buildDiagnostics({ error: new Error("x"), scope: "app" });
    expect(report).toContain("save_settings ok");
  });
});
