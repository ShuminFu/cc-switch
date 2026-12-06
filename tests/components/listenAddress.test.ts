import { describe, expect, it } from "vitest";
import {
  isExposedAddress,
  parseListenAddress,
} from "@/components/proxy/listenAddress";

describe("parseListenAddress", () => {
  it.each([
    ["127.0.0.1", "127.0.0.1"],
    ["localhost", "127.0.0.1"],
    ["  localhost  ", "127.0.0.1"],
    ["127.5.0.1", "127.5.0.1"],
    ["::1", "::1"],
    ["0:0:0:0:0:0:0:1", "::1"],
  ])("classifies %s as loopback", (input, normalized) => {
    expect(parseListenAddress(input)).toEqual({
      ok: true,
      normalized,
      scope: "loopback",
    });
    expect(isExposedAddress(input)).toBe(false);
  });

  it.each([
    ["0.0.0.0", "0.0.0.0"],
    ["::", "::"],
    ["0:0:0:0:0:0:0:0", "::"],
  ])("classifies %s as wildcard", (input, normalized) => {
    expect(parseListenAddress(input)).toEqual({
      ok: true,
      normalized,
      scope: "wildcard",
    });
    expect(isExposedAddress(input)).toBe(true);
  });

  it.each([
    ["192.168.1.2", "192.168.1.2"],
    ["10.0.0.5", "10.0.0.5"],
    ["fe80::1", "fe80::1"],
    // IPv4-mapped IPv6 loopback is deliberately treated as a network address:
    // the IPv6 socket semantics differ per OS, so we warn rather than guess.
    ["::ffff:127.0.0.1", "::ffff:7f00:1"],
  ])("classifies %s as network", (input, normalized) => {
    expect(parseListenAddress(input)).toEqual({
      ok: true,
      normalized,
      scope: "network",
    });
    expect(isExposedAddress(input)).toBe(true);
  });

  it.each([
    "256.1.1.1",
    "abc",
    "",
    "   ",
    "1.2.3",
    "1.2.3.4.5",
    "fe80::1%eth0",
  ])("rejects invalid input %j", (input) => {
    expect(parseListenAddress(input)).toEqual({ ok: false });
    expect(isExposedAddress(input)).toBe(false);
  });
});
