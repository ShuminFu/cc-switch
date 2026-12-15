import { describe, expect, it } from "vitest";
import { urlHostIs } from "./urlHost";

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
