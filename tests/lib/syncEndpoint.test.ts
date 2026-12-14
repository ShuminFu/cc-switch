import { describe, expect, it } from "vitest";
import { isInsecureHttpEndpoint } from "@/lib/utils/syncEndpoint";

describe("isInsecureHttpEndpoint (CCS-134)", () => {
  it("flags plain http to LAN or internet hosts", () => {
    expect(isInsecureHttpEndpoint("http://your-nas-ip:5005/")).toBe(true);
    expect(isInsecureHttpEndpoint("http://192.168.1.10:5005/")).toBe(true);
    expect(isInsecureHttpEndpoint(" HTTP://minio.lan:9000 ")).toBe(true);
  });

  it("accepts https, loopback http and empty values", () => {
    expect(isInsecureHttpEndpoint("https://your-nas-ip:5006/")).toBe(false);
    expect(isInsecureHttpEndpoint("http://127.0.0.1:8080/dav")).toBe(false);
    expect(isInsecureHttpEndpoint("http://localhost:9000")).toBe(false);
    expect(isInsecureHttpEndpoint("http://[::1]:9000")).toBe(false);
    expect(isInsecureHttpEndpoint("minio.example.com:9000")).toBe(false);
    expect(isInsecureHttpEndpoint("")).toBe(false);
    expect(isInsecureHttpEndpoint(undefined)).toBe(false);
  });
});
