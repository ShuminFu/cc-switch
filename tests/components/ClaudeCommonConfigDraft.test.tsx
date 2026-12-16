import { useState, type ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { useCommonConfigSnippet } from "@/components/providers/forms/hooks/useCommonConfigSnippet";
import { server } from "../msw/server";

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    title,
    onClose,
    children,
    footer,
  }: {
    isOpen: boolean;
    title: string;
    onClose: () => void;
    children: ReactNode;
    footer?: ReactNode;
  }) =>
    isOpen ? (
      <div data-testid="common-config-panel">
        <button type="button" onClick={onClose}>
          panel-esc
        </button>
        <h2>{title}</h2>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
}));

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
    ariaLabel,
  }: {
    value: string;
    onChange: (value: string) => void;
    ariaLabel?: string;
  }) => (
    <textarea
      aria-label={ariaLabel}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const STORED = '{\n  "includeCoAuthoredBy": false\n}';
const INITIAL = JSON.stringify(
  { includeCoAuthoredBy: false, env: { ANTHROPIC_AUTH_TOKEN: "k" } },
  null,
  2,
);

let setCalls: string[] = [];
let failSave = false;

function Harness() {
  const [config, setConfig] = useState(INITIAL);
  const [open, setOpen] = useState(false);
  const cc = useCommonConfigSnippet({
    settingsConfig: config,
    onConfigChange: setConfig,
    initialData: { settingsConfig: JSON.parse(INITIAL) },
    initialEnabled: true,
  });
  return (
    <>
      <output data-testid="use-common">{String(cc.useCommonConfig)}</output>
      <output data-testid="form-config">{config}</output>
      <CommonConfigEditor
        value={config}
        onChange={setConfig}
        useCommonConfig={cc.useCommonConfig}
        onCommonConfigToggle={cc.handleCommonConfigToggle}
        commonConfigSnippet={cc.commonConfigSnippet}
        onCommonConfigSnippetSave={cc.saveCommonConfigSnippet}
        commonConfigError={cc.commonConfigError}
        onEditClick={() => setOpen(true)}
        isModalOpen={open}
        onModalClose={() => setOpen(false)}
        onExtract={cc.handleExtract}
        isExtracting={cc.isExtracting}
      />
    </>
  );
}

const modalEditor = () =>
  screen.getByLabelText("Edit Common Config Snippet") as HTMLTextAreaElement;

async function openModal() {
  fireEvent.click(screen.getByRole("button", { name: "Edit Common Config" }));
  await screen.findByTestId("common-config-panel");
}

async function renderReady() {
  render(<Harness />);
  await waitFor(() =>
    expect(screen.getByTestId("use-common").textContent).toBe("true"),
  );
}

// CCS-085: the Claude common-config modal is a draft like Codex and Gemini.
describe("Claude common-config modal draft", () => {
  beforeEach(() => {
    setCalls = [];
    failSave = false;
    server.use(
      http.post("http://tauri.local/get_common_config_snippet", () =>
        HttpResponse.json(STORED),
      ),
      http.post(
        "http://tauri.local/set_common_config_snippet",
        async ({ request }) => {
          const body = (await request.json()) as { snippet: string };
          setCalls.push(body.snippet);
          if (failSave) {
            return HttpResponse.json("disk full", { status: 500 });
          }
          return HttpResponse.json(null);
        },
      ),
    );
  });

  it("typing makes no set_common_config_snippet call; Cancel keeps the stored snippet", async () => {
    await renderReady();
    await openModal();
    fireEvent.change(modalEditor(), { target: { value: "{" } });
    fireEvent.change(modalEditor(), { target: { value: "{}" } });
    fireEvent.change(modalEditor(), {
      target: { value: '{ "env": { "X": "1" } }' },
    });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCalls).toEqual([]);
    expect(screen.getByTestId("use-common").textContent).toBe("true");

    await openModal();
    expect(modalEditor().value).toBe(STORED);
  });

  it("clearing the editor and pressing Esc leaves the stored snippet unchanged", async () => {
    await renderReady();
    await openModal();
    fireEvent.change(modalEditor(), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "panel-esc" }));
    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCalls).toEqual([]);
    expect(screen.getByTestId("use-common").textContent).toBe("true");
    expect(screen.getByTestId("form-config").textContent).toContain(
      "includeCoAuthoredBy",
    );
  });

  it("Save calls the API once and swaps the snippet in the form", async () => {
    await renderReady();
    await openModal();
    const next = '{\n  "env": { "DISABLE_AUTOUPDATER": "1" }\n}';
    fireEvent.change(modalEditor(), { target: { value: next } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(
        screen.queryByTestId("common-config-panel"),
      ).not.toBeInTheDocument(),
    );
    expect(setCalls).toEqual([next]);
    const form = JSON.parse(screen.getByTestId("form-config").textContent!);
    expect(form.includeCoAuthoredBy).toBeUndefined();
    expect(form.env.DISABLE_AUTOUPDATER).toBe("1");
    expect(form.env.ANTHROPIC_AUTH_TOKEN).toBe("k");
  });

  it("a failed save keeps the modal open with an error", async () => {
    failSave = true;
    await renderReady();
    await openModal();
    fireEvent.change(modalEditor(), {
      target: { value: '{ "env": { "X": "1" } }' },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(setCalls).toHaveLength(1));
    expect(screen.getByTestId("common-config-panel")).toBeInTheDocument();
    expect(screen.getByTestId("form-config").textContent).toContain(
      "includeCoAuthoredBy",
    );
  });
});
