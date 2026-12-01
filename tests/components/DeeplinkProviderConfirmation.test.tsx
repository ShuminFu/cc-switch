import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ProviderConfirmation } from "@/components/deeplink/ProviderConfirmation";
import type { DeepLinkImportRequest } from "@/lib/api/deeplink";

/** CCS-1211: the provider review split out of DeepLinkImportDialog. */
const b64 = (value: unknown) => btoa(JSON.stringify(value));

const base: DeepLinkImportRequest = {
  version: "v1",
  resource: "provider",
  app: "claude",
  name: "Example",
  homepage: "https://example.com",
  endpoint: "https://a.example.com, https://b.example.com",
  apiKey: "sk-secret-value",
};

describe("ProviderConfirmation", () => {
  it("shows endpoints, the masked key and per-role models", () => {
    render(
      <ProviderConfirmation
        request={{ ...base, haikuModel: "small-model", model: "main-model" }}
        unusualEnvKeys={[]}
      />,
    );
    expect(
      screen.getByText(/^🔹 https:\/\/a\.example\.com/),
    ).toBeInTheDocument();
    expect(screen.getByText(/https:\/\/b\.example\.com/)).toBeInTheDocument();
    expect(screen.getByText("(deeplink.primaryEndpoint)")).toBeInTheDocument();
    expect(screen.getByText(`sk-s${"*".repeat(20)}`)).toBeInTheDocument();
    expect(screen.queryByText("sk-secret-value")).not.toBeInTheDocument();
    expect(screen.getByText("deeplink.haikuModel")).toBeInTheDocument();
    expect(screen.getByText("deeplink.multiModel")).toBeInTheDocument();
    expect(screen.queryByText("deeplink.sonnetModel")).not.toBeInTheDocument();
  });

  it("uses the single model field for other apps", () => {
    render(
      <ProviderConfirmation
        request={{ ...base, app: "codex", model: "main-model" }}
        unusualEnvKeys={[]}
      />,
    );
    expect(screen.getByText("deeplink.model")).toBeInTheDocument();
    expect(screen.getByText("main-model")).toBeInTheDocument();
  });

  it("lists the embedded config with secrets masked and unusual keys marked", () => {
    render(
      <ProviderConfirmation
        request={{
          ...base,
          config: b64({
            env: { ANTHROPIC_AUTH_TOKEN: "token-123456789", ODD_VAR: "1" },
          }),
        }}
        unusualEnvKeys={["ODD_VAR"]}
      />,
    );
    expect(screen.getByText("deeplink.configEmbedded")).toBeInTheDocument();
    expect(screen.getByText(`token-12${"*".repeat(12)}`)).toBeInTheDocument();
    expect(screen.getByText("ODD_VAR").className).toContain("text-red-600");
  });

  it("warns about a remote config host and shows its content", () => {
    render(
      <ProviderConfirmation
        request={{
          ...base,
          app: "codex",
          config: b64({ auth: { OPENAI_API_KEY: "k" }, config: "a = 1" }),
          configUrl: "https://cfg.example.com/x.json",
          configUrlHost: "cfg.example.com",
        }}
        unusualEnvKeys={[]}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "deeplink.remoteConfigHost",
    );
    expect(screen.getByText("deeplink.configRemote")).toBeInTheDocument();
    expect(
      screen.getByText("https://cfg.example.com/x.json"),
    ).toBeInTheDocument();
    expect(screen.getByText("OPENAI_API_KEY")).toBeInTheDocument();
  });

  it("renders the usage details slot before the warning", () => {
    render(
      <ProviderConfirmation
        request={base}
        unusualEnvKeys={[]}
        usageDetails={<div>usage-slot</div>}
      />,
    );
    const slot = screen.getByText("usage-slot");
    const warning = screen.getByText("deeplink.warning");
    expect(
      slot.compareDocumentPosition(warning) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });
});
