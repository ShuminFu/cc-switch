import fs from "node:fs";
import path from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { isValidElement, type ReactElement } from "react";

const sonnerMock = vi.hoisted(() =>
  Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }),
);
vi.mock("sonner", () => ({ toast: sonnerMock }));

const openExternal = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/settings", () => ({ settingsApi: { openExternal } }));
const copyText = vi.hoisted(() => vi.fn());
vi.mock("@/lib/clipboard", () => ({ copyText }));

import {
  DOCUMENTED_ERROR_CODES,
  clearRecentErrors,
  errorCodeAnchor,
  errorDocsUrl,
  errorReportText,
  manualLang,
  recordCommandError,
  takeRecentErrorCode,
} from "@/lib/errors/errorCodes";
import { toast } from "@/lib/toast";
import { CommandError, invoke } from "@/lib/tauri";
import { ErrorToastDetails } from "@/components/ErrorToastDetails";

const root = path.resolve(__dirname, "../..");
const read = (rel: string) => fs.readFileSync(path.join(root, rel), "utf8");

/** Codes listed in the first column of docs/dev/error-codes.md. */
function documentedCodes(): string[] {
  const codes: string[] = [];
  for (const line of read("docs/dev/error-codes.md").split("\n")) {
    const cell = line.match(/^\| ([^|]+) \|/)?.[1];
    if (!cell) continue;
    for (const m of cell.matchAll(/`([A-Z][A-Z0-9_]+)`/g)) codes.push(m[1]);
  }
  return codes;
}

describe("error code catalogue (DX-09)", () => {
  it("knows every code from docs/dev/error-codes.md", () => {
    const codes = documentedCodes();
    expect(codes.length).toBeGreaterThan(10);
    expect([...DOCUMENTED_ERROR_CODES].sort()).toEqual([...codes].sort());
  });

  it.each(["en", "zh", "ja", "de"])(
    "has a manual anchor for every code in %s",
    (lang) => {
      const page = read(`docs/user-manual/${lang}/5-faq/5.5-errors.md`);
      const anchors = [
        ...DOCUMENTED_ERROR_CODES,
        "usage_script.timeout",
        "sync.passphrase_wrong",
      ].map(errorCodeAnchor);
      for (const anchor of anchors) {
        expect(page, `${lang}: #${anchor}`).toContain(`id="${anchor}"`);
      }
    },
  );

  it("builds anchors and manual URLs", () => {
    expect(errorCodeAnchor("JSON_PARSE")).toBe("err-json-parse");
    expect(errorCodeAnchor("usage_script.timeout")).toBe("err-localized");
    expect(errorCodeAnchor("sync.passphrase_required")).toBe(
      "err-sync-passphrase",
    );
    expect(manualLang("zh-TW")).toBe("zh");
    expect(manualLang("fr")).toBe("en");
    expect(manualLang(undefined)).toBe("en");
    expect(errorDocsUrl("IO", "ja")).toBe(
      "https://github.com/farion1231/cc-switch/blob/main/docs/user-manual/ja/5-faq/5.5-errors.md#err-io",
    );
    expect(errorReportText("IO", "boom")).toBe("CC Switch error IO: boom");
  });
});

describe("recent command errors", () => {
  beforeEach(() => clearRecentErrors());

  it("matches the toast that shows the error, once", () => {
    recordCommandError({ code: "IO", message: "disk full" }, 1000);
    expect(takeRecentErrorCode("unrelated", 1001)).toBeUndefined();
    expect(takeRecentErrorCode("Save failed: disk full", 1002)).toBe("IO");
    expect(takeRecentErrorCode("Save failed: disk full", 1003)).toBeUndefined();
  });

  it("matches localized variants and forgets old errors", () => {
    recordCommandError(
      {
        code: "usage_script.timeout",
        message: "超时 (timeout)",
        params: { zh: "超时", en: "timeout" },
      },
      0,
    );
    expect(takeRecentErrorCode("Query failed: timeout", 20_000)).toBe(
      undefined,
    );
    recordCommandError({ code: "LOCK", message: "poisoned" }, 30_000);
    recordCommandError({ code: "DATABASE", message: "poisoned" }, 30_001);
    // Most recent wins.
    expect(takeRecentErrorCode("poisoned", 30_002)).toBe("DATABASE");
  });

  it("ignores errors without text", () => {
    recordCommandError({ code: "IO", message: "  " }, 0);
    expect(takeRecentErrorCode("  ", 1)).toBeUndefined();
    expect(takeRecentErrorCode("", 1)).toBeUndefined();
  });

  it("is fed by invoke()", async () => {
    const tauriCore = await import("@tauri-apps/api/core");
    const spy = vi
      .spyOn(tauriCore, "invoke")
      .mockRejectedValueOnce({ code: "DATABASE", message: "db locked" });
    await expect(invoke("anything")).rejects.toBeInstanceOf(CommandError);
    expect(takeRecentErrorCode("Failed: db locked")).toBe("DATABASE");
    spy.mockRestore();
  });
});

describe("toast wrapper", () => {
  beforeEach(() => clearRecentErrors());

  it("passes plain error toasts through unchanged", () => {
    toast.error("Something failed");
    expect(sonnerMock.error).toHaveBeenCalledWith("Something failed");
    toast.error("Other", { description: "x" });
    expect(sonnerMock.error).toHaveBeenLastCalledWith("Other", {
      description: "x",
    });
  });

  it("delegates other methods to sonner", () => {
    toast.success("ok");
    expect(sonnerMock.success).toHaveBeenCalledWith("ok");
    toast("plain");
    expect(sonnerMock).toHaveBeenCalledWith("plain");
  });

  it("adds the code of a recorded error to its toast", () => {
    recordCommandError({ code: "IO", message: "disk full" });
    toast.error("Save failed", { description: "disk full", duration: 1000 });
    const [title, data] = sonnerMock.error.mock.calls.at(-1)!;
    expect(title).toBe("Save failed");
    expect(data.duration).toBe(1000);
    const description = data.description as ReactElement<{
      code: string;
      message: string;
    }>;
    expect(isValidElement(description)).toBe(true);
    expect(description.props.code).toBe("IO");
    expect(description.props.message).toBe("Save failed\ndisk full");
  });

  it("uses an explicit error option", () => {
    toast.error("Delete failed", {
      error: new CommandError("NO_PROVIDERS_CONFIGURED", "none"),
    });
    const [, data] = sonnerMock.error.mock.calls.at(-1)!;
    expect(data.error).toBeUndefined();
    expect(data.duration).toBe(6000);
    expect(data.description.props.code).toBe("NO_PROVIDERS_CONFIGURED");
  });
});

describe("ErrorToastDetails", () => {
  it("shows the code, links to the manual and copies details", async () => {
    copyText.mockResolvedValueOnce(undefined);
    render(
      <ErrorToastDetails
        code="DATABASE"
        message="Save failed: db locked"
        description="db locked"
      />,
    );
    expect(screen.getByTestId("error-toast-code")).toHaveTextContent(
      "DATABASE",
    );
    expect(screen.getByText("db locked")).toBeInTheDocument();

    fireEvent.click(screen.getByText("errors.toast.learnMore"));
    expect(openExternal).toHaveBeenCalledWith(
      expect.stringMatching(/5\.5-errors\.md#err-database$/),
    );

    fireEvent.click(screen.getByText("errors.toast.copy"));
    expect(copyText).toHaveBeenCalledWith(
      "CC Switch error DATABASE: Save failed: db locked",
    );
    await waitFor(() =>
      expect(screen.getByText("errors.toast.copied")).toBeInTheDocument(),
    );
  });

  it("keeps quiet when the clipboard is unavailable", async () => {
    copyText.mockRejectedValueOnce(new Error("no clipboard"));
    render(<ErrorToastDetails code="IO" message="m" />);
    fireEvent.click(screen.getByText("errors.toast.copy"));
    await waitFor(() => expect(copyText).toHaveBeenCalled());
    expect(screen.getByText("errors.toast.copy")).toBeInTheDocument();
  });
});
