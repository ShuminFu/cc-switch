import { describe, expect, it } from "vitest";
import { isLoopbackListenAddress } from "@/components/proxy/LanAccessNotice";

describe("isLoopbackListenAddress", () => {
  it("treats loopback addresses as local-only", () => {
    for (const a of [
      "127.0.0.1",
      "127.0.0.2",
      "::1",
      "[::1]",
      "localhost",
      "",
    ]) {
      expect(isLoopbackListenAddress(a)).toBe(true);
    }
  });

  it("flags addresses reachable from the network", () => {
    for (const a of ["0.0.0.0", "::", "192.168.1.10", "10.0.0.5"]) {
      expect(isLoopbackListenAddress(a)).toBe(false);
    }
  });
});
