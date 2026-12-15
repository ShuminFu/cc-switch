import { describe, expect, it } from "vitest";
import { urlHostIs, urlHostOf, urlMatches } from "./urlHost";

describe("urlHostIs", () => {
  it("matches the domain and its subdomains", () => {
    expect(urlHostIs("https://githubcopilot.com", "githubcopilot.com")).toBe(
      true,
    );
    expect(
      urlHostIs("https://api.githubcopilot.com/v1", "githubcopilot.com"),
    ).toBe(true);
    expect(
      urlHostIs("https://API.Business.GithubCopilot.com.", "githubcopilot.com"),
    ).toBe(true);
    expect(urlHostIs("dav.jianguoyun.com/dav/", "jianguoyun.com")).toBe(true);
  });

  it("does not match the domain elsewhere in the URL", () => {
    for (const url of [
      "https://evil.example/githubcopilot.com",
      "https://evil.example/?u=https://api.githubcopilot.com",
      "https://githubcopilot.com.evil.example/",
      "https://notgithubcopilot.com/",
      "https://githubcopilot.com@evil.example/",
      "",
      "not a url at all",
    ]) {
      expect(urlHostIs(url, "githubcopilot.com")).toBe(false);
    }
  });
});

describe("urlMatches (CCS-041)", () => {
  it("requires the host and a path prefix on segment boundaries", () => {
    expect(
      urlMatches("https://opencode.ai/zen/go", "opencode.ai", "/zen/go"),
    ).toBe(true);
    expect(
      urlMatches("https://opencode.ai/zen/go/v1", "opencode.ai", "/zen/go"),
    ).toBe(true);
    for (const url of [
      "https://opencode.ai/zen/gox",
      "https://opencode.ai/zen/v1",
      "https://relay.example/opencode.ai/zen/go",
      "https://opencode.ai.evil.example/zen/go",
      "https://opencode.ai@evil.example/zen/go",
    ]) {
      expect(urlMatches(url, "opencode.ai", "/zen/go")).toBe(false);
    }
  });

  it("returns the parsed host", () => {
    expect(urlHostOf("https://User@API.Example.com.:8443/v1")).toBe(
      "api.example.com",
    );
    expect(urlHostOf("")).toBeNull();
  });
});
