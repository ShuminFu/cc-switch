import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { http, HttpResponse } from "msw";
import { server } from "../msw/server";
import { AboutSection } from "@/components/settings/AboutSection";

const TAURI_ENDPOINT = "http://tauri.local";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
  },
}));

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: async () => "3.19.0",
}));

vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => ({
    hasUpdate: false,
    updateInfo: null,
    checkUpdate: vi.fn(async () => false),
    resetDismiss: vi.fn(),
    isChecking: false,
  }),
}));

vi.mock("framer-motion", () => {
  const strip = ({ initial, animate, exit, transition, ...props }: any) =>
    props;
  return {
    motion: {
      section: ({ children, ...props }: any) => (
        <section {...strip(props)}>{children}</section>
      ),
      div: ({ children, ...props }: any) => (
        <div {...strip(props)}>{children}</div>
      ),
    },
  };
});

const REPORT =
  "```text\nCC Switch diagnostics\napp_version: 3.19.0\nportable: no\n```";

let clipboardWriteText: ReturnType<typeof vi.fn>;
let nativeClipboardPayloads: unknown[];

const useDiagnosticsHandlers = (options?: {
  reportFails?: boolean;
  nativeClipboardFails?: boolean;
}) => {
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_tool_versions`, () =>
      HttpResponse.json([]),
    ),
    http.post(`${TAURI_ENDPOINT}/get_diagnostics_report`, () =>
      options?.reportFails
        ? HttpResponse.text("database is locked", { status: 500 })
        : HttpResponse.json(REPORT),
    ),
    http.post(
      `${TAURI_ENDPOINT}/copy_text_to_clipboard`,
      async ({ request }) => {
        if (options?.nativeClipboardFails) {
          return HttpResponse.text("clipboard unavailable", { status: 500 });
        }
        nativeClipboardPayloads.push(await request.json());
        return HttpResponse.json(true);
      },
    ),
  );
};

const clickCopyDiagnostics = async () => {
  const button = await screen.findByRole("button", {
    name: "settings.copyDiagnostics",
  });
  fireEvent.click(button);
};

describe("AboutSection copy diagnostics", () => {
  beforeEach(() => {
    nativeClipboardPayloads = [];
    clipboardWriteText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: clipboardWriteText },
      configurable: true,
    });
  });

  afterEach(() => {
    Reflect.deleteProperty(navigator, "clipboard");
  });

  it("copies the diagnostics report and shows the success toast", async () => {
    useDiagnosticsHandlers();
    render(<AboutSection isPortable={false} />);

    await clickCopyDiagnostics();

    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.diagnosticsCopied",
        expect.anything(),
      ),
    );
    expect(nativeClipboardPayloads).toEqual([{ text: REPORT }]);
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("falls back to the web clipboard when the native clipboard fails", async () => {
    useDiagnosticsHandlers({ nativeClipboardFails: true });
    render(<AboutSection isPortable={false} />);

    await clickCopyDiagnostics();

    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.diagnosticsCopied",
        expect.anything(),
      ),
    );
    expect(clipboardWriteText).toHaveBeenCalledWith(REPORT);
  });

  it("shows the failure toast when the report cannot be built", async () => {
    useDiagnosticsHandlers({ reportFails: true });
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => {});
    render(<AboutSection isPortable={false} />);

    await clickCopyDiagnostics();

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        "settings.diagnosticsFailed",
        expect.objectContaining({
          description: expect.stringContaining("database is locked"),
        }),
      ),
    );
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(nativeClipboardPayloads).toEqual([]);
    expect(clipboardWriteText).not.toHaveBeenCalled();
    consoleError.mockRestore();
  });
});
