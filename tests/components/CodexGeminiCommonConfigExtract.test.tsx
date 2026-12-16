import { useState, type ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CommonConfigModal } from "@/components/providers/forms/CommonConfigModal";
import { useCodexCommonConfig } from "@/components/providers/forms/hooks/useCodexCommonConfig";
import { useGeminiCommonConfig } from "@/components/providers/forms/hooks/useGeminiCommonConfig";
import { server } from "../msw/server";

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    onClose,
    children,
    footer,
  }: {
    isOpen: boolean;
    onClose: () => void;
    children: ReactNode;
    footer?: ReactNode;
  }) =>
    isOpen ? (
      <div data-testid="common-config-panel">
        <button type="button" onClick={onClose}>
          panel-esc
        </button>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="snippet-draft"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const EXTRACTED = {
  codex: 'model_reasoning_effort = "high"\n',
  gemini: '{\n  "GEMINI_MODEL": "gemini-2.5-pro"\n}',
};

let setCalls: { app: string; snippet: string }[] = [];

interface HookLike {
  commonConfigSnippet: string;
  isExtracting: boolean;
  handleExtract: () => Promise<string | undefined>;
  handleCommonConfigSnippetChange: (
    value: string,
  ) => boolean | Promise<boolean>;
}

function ModalHarness({ cc }: { cc: HookLike }) {
  const [open, setOpen] = useState(true);
  return (
    <>
      <output data-testid="stored-snippet">{cc.commonConfigSnippet}</output>
      <button type="button" onClick={() => setOpen(true)}>
        reopen
      </button>
      <CommonConfigModal
        isOpen={open}
        onClose={() => setOpen(false)}
        title="Common config"
        value={cc.commonConfigSnippet}
        language="json"
        placeholder=""
        onExtract={cc.handleExtract}
        isExtracting={cc.isExtracting}
        onSave={cc.handleCommonConfigSnippetChange}
      />
    </>
  );
}

function CodexHarness() {
  const [config, setConfig] = useState('model = "gpt-5"\n');
  const cc = useCodexCommonConfig({
    codexConfig: config,
    onConfigChange: setConfig,
  });
  return <ModalHarness cc={cc} />;
}

const envToObj = (value: string) => {
  try {
    return JSON.parse(value || "{}") as Record<string, string>;
  } catch {
    return {};
  }
};

function GeminiHarness() {
  const [env, setEnv] = useState('{ "GEMINI_API_KEY": "k" }');
  const cc = useGeminiCommonConfig({
    envValue: env,
    onEnvChange: setEnv,
    envStringToObj: envToObj,
    envObjToString: (obj) => JSON.stringify(obj),
  });
  return <ModalHarness cc={cc} />;
}

const draft = () =>
  screen.getByLabelText("snippet-draft") as HTMLTextAreaElement;

// Review B23 / CCS-085: Extract only fills the modal draft for Codex and
// Gemini too; nothing is saved until Save, so Cancel/Esc discards it.
describe.each([
  ["codex", CodexHarness],
  ["gemini", GeminiHarness],
] as const)("%s common-config Extract", (app, Harness) => {
  beforeEach(() => {
    setCalls = [];
    server.use(
      http.post("http://tauri.local/extract_common_config_snippet", () =>
        HttpResponse.json(EXTRACTED[app]),
      ),
      http.post(
        "http://tauri.local/set_common_config_snippet",
        async ({ request }) => {
          const body = (await request.json()) as {
            appType: string;
            snippet: string;
          };
          setCalls.push({ app: body.appType, snippet: body.snippet });
          return HttpResponse.json(null);
        },
      ),
    );
  });

  async function renderAndExtract() {
    render(<Harness />);
    await screen.findByTestId("common-config-panel");
    const stored = screen.getByTestId("stored-snippet").textContent;
    fireEvent.click(
      screen.getByRole("button", { name: /Extract from Editor/ }),
    );
    await waitFor(() => expect(draft().value).toBe(EXTRACTED[app]));
    return stored;
  }

  it("Extract then Cancel makes no set_common_config_snippet call", async () => {
    const stored = await renderAndExtract();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCalls).toEqual([]);
    expect(screen.getByTestId("stored-snippet").textContent).toBe(stored);

    fireEvent.click(screen.getByRole("button", { name: "reopen" }));
    expect(draft().value).toBe(stored);
  });

  it("Extract then Esc makes no set_common_config_snippet call", async () => {
    const stored = await renderAndExtract();
    fireEvent.click(screen.getByRole("button", { name: "panel-esc" }));
    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCalls).toEqual([]);
    expect(screen.getByTestId("stored-snippet").textContent).toBe(stored);
  });

  it("Extract then Save stores the extracted snippet", async () => {
    await renderAndExtract();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(setCalls).toHaveLength(1));
    expect(setCalls[0].snippet).toBe(EXTRACTED[app]);
  });
});
