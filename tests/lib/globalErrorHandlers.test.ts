import { describe, expect, it, vi } from "vitest";

const toastError = vi.hoisted(() => vi.fn());
vi.mock("sonner", () => ({ toast: { error: toastError } }));

import {
  installGlobalErrorHandlers,
  resetGlobalErrorHandlersForTest,
} from "@/lib/globalErrorHandlers";

describe("global error handlers (CCS-526)", () => {
  it("logs and toasts unhandled rejections without leaking secrets", () => {
    resetGlobalErrorHandlersForTest();
    const target = new EventTarget() as unknown as Window;
    installGlobalErrorHandlers(target);
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => {});

    const event = new Event("unhandledrejection") as Event & {
      reason: unknown;
    };
    event.reason = new Error(
      "request failed for key sk-ant-SECRETSECRETSECRET",
    );
    target.dispatchEvent(event);

    expect(consoleError).toHaveBeenCalled();
    expect(toastError).toHaveBeenCalledTimes(1);
    const [, options] = toastError.mock.calls[0] as [
      string,
      { description: string },
    ];
    expect(options.description).toContain("request failed");
    expect(options.description).not.toContain("SECRETSECRETSECRET");
    consoleError.mockRestore();
  });
});
