import { describe, expect, it } from "vitest";
import { checkListenAddress } from "@/utils/listenAddress";

describe("checkListenAddress (CCS-401)", () => {
  it("accepts loopback addresses", () => {
    expect(checkListenAddress("127.0.0.1")).toEqual({
      ok: true,
      address: "127.0.0.1",
    });
    expect(checkListenAddress(" localhost ")).toEqual({
      ok: true,
      address: "127.0.0.1",
    });
    expect(checkListenAddress("::1")).toEqual({ ok: true, address: "::1" });
    expect(checkListenAddress("127.0.0.2").ok).toBe(true);
  });

  it("refuses a network bind without inbound keys", () => {
    for (const addr of ["0.0.0.0", "::", "192.168.1.10", "10.0.0.1"]) {
      expect(checkListenAddress(addr)).toEqual({
        ok: false,
        reason: "nonLoopback",
      });
    }
  });

  it("rejects malformed addresses", () => {
    for (const addr of ["", "example.com", "256.0.0.1", "1.2.3"]) {
      expect(checkListenAddress(addr)).toEqual({
        ok: false,
        reason: "invalid",
      });
    }
  });
});
