import { describe, expect, it } from "vitest";
import { checkListenAddress } from "@/utils/listenAddress";

describe("checkListenAddress with inbound keys (CCS-711)", () => {
  it("allows a network bind once an inbound key exists", () => {
    for (const addr of ["0.0.0.0", "::", "192.168.1.10"]) {
      expect(checkListenAddress(addr, { hasInboundKeys: true })).toEqual({
        ok: true,
        address: addr,
        network: true,
      });
      expect(checkListenAddress(addr, { hasInboundKeys: false })).toEqual({
        ok: false,
        reason: "nonLoopback",
      });
    }
  });

  it("loopback binds are unaffected", () => {
    expect(checkListenAddress("127.0.0.1", { hasInboundKeys: true })).toEqual({
      ok: true,
      address: "127.0.0.1",
    });
    expect(checkListenAddress("example.com", { hasInboundKeys: true })).toEqual(
      { ok: false, reason: "invalid" },
    );
  });
});
