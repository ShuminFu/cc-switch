import { beforeEach, describe, expect, it, vi } from "vitest";

const tauriInvoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauriInvoke }));

import { CommandError, invoke, isAppError } from "@/lib/api/invoke";

describe("invoke wrapper (REF-01)", () => {
  beforeEach(() => {
    tauriInvoke.mockReset();
  });

  it("turns structured backend errors into CommandError with the same text", async () => {
    tauriInvoke.mockImplementation(async () => {
      throw {
        code: "LOCALIZED",
        message: "价格无效 (Invalid price)",
        key: "usage.invalidPrice",
        en: "Invalid price",
      };
    });
    let err: CommandError | undefined;
    try {
      await invoke("x");
    } catch (e) {
      err = e as CommandError;
    }
    expect(err).toBeInstanceOf(CommandError);
    expect(String(err)).toBe("价格无效 (Invalid price)");
    expect(err?.message).toBe("价格无效 (Invalid price)");
    expect(err?.key).toBe("usage.invalidPrice");
    expect(isAppError(err, "LOCALIZED")).toBe(true);
    expect(isAppError(err, "IO")).toBe(false);
  });

  it("keeps the SQLite category of database errors as detail", async () => {
    tauriInvoke.mockRejectedValueOnce({
      code: "DATABASE",
      message: "数据库错误: database is locked",
      detail: "DATABASE_BUSY",
    });
    const err = (await invoke("x").catch((e: unknown) => e)) as CommandError;
    expect(isAppError(err, "DATABASE")).toBe(true);
    expect(err?.detail).toBe("DATABASE_BUSY");
    expect(String(err)).toBe("数据库错误: database is locked");
  });

  it("passes string errors and results through unchanged", async () => {
    tauriInvoke.mockRejectedValueOnce("plain failure");
    await expect(invoke("x")).rejects.toBe("plain failure");
    tauriInvoke.mockResolvedValueOnce(42);
    await expect(invoke<number>("y", { a: 1 })).resolves.toBe(42);
    expect(tauriInvoke).toHaveBeenLastCalledWith("y", { a: 1 }, undefined);
  });
});
