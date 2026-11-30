import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

const getAllServers = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/mcp", () => ({ mcpApi: { getAllServers } }));

import {
  McpConfirmation,
  isSecretEnvKey,
} from "@/components/deeplink/McpConfirmation";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";

const encode = (obj: unknown) =>
  btoa(unescape(encodeURIComponent(JSON.stringify(obj))));

function renderConfirmation(
  servers: Record<string, unknown>,
  onChange = vi.fn(),
) {
  const request = {
    resource: "mcp",
    apps: "claude,codex",
    config: encode({ mcpServers: servers }),
  } as unknown as DeepLinkImportRequest;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <McpConfirmation request={request} onChange={onChange} />
    </QueryClientProvider>,
  );
  return onChange;
}

describe("McpConfirmation (FEAT-05)", () => {
  it("shows env values, masking secret-looking keys until revealed", async () => {
    getAllServers.mockResolvedValue({});
    renderConfirmation({
      search: {
        command: "npx",
        args: ["-y", "search-mcp"],
        env: { API_KEY: "sk-live-123456", REGION: "eu-west-1" },
      },
    });

    // non-secret value is shown as-is
    expect(await screen.findByTestId("env-value-REGION")).toHaveTextContent(
      "eu-west-1",
    );
    // secret value is masked
    const secret = screen.getByTestId("env-value-API_KEY");
    expect(secret).not.toHaveTextContent("sk-live-123456");
    expect(secret.textContent).toMatch(/^•+$/);

    // reveal, then hide again
    fireEvent.click(
      screen.getByRole("button", { name: "deeplink.mcp.revealValue" }),
    );
    expect(secret).toHaveTextContent("sk-live-123456");
    fireEvent.click(
      screen.getByRole("button", { name: "deeplink.mcp.hideValue" }),
    );
    expect(secret).not.toHaveTextContent("sk-live-123456");
  });

  it("asks before re-enabling servers that already exist (opt-in)", async () => {
    getAllServers.mockResolvedValue({ existing: { id: "existing" } });
    const onChange = renderConfirmation({
      existing: { command: "uvx", args: ["tool"] },
      fresh: { url: "https://example.com/mcp", type: "http" },
    });

    expect(
      await screen.findByText("deeplink.mcp.alreadyExists"),
    ).toBeInTheDocument();
    const optIn = screen.getByRole("checkbox");
    expect(optIn).not.toBeChecked();
    fireEvent.click(optIn);
    expect(onChange).toHaveBeenCalledWith({ mergeExistingMcpApps: true });
  });

  it("classifies secret env keys", () => {
    for (const k of [
      "API_KEY",
      "GITHUB_TOKEN",
      "DB_PASSWORD",
      "AUTH",
      "secret",
    ])
      expect(isSecretEnvKey(k)).toBe(true);
    for (const k of ["REGION", "NODE_ENV", "PORT", "LOG_LEVEL"])
      expect(isSecretEnvKey(k)).toBe(false);
  });
});
