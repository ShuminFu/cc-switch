import fs from "node:fs";
import path from "node:path";
import type { ReactNode } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { useForm } from "react-hook-form";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Form } from "@/components/ui/form";
import { ClaudeDesktopProviderForm } from "@/components/providers/forms/ClaudeDesktopProviderForm";
import { HermesFormFields } from "@/components/providers/forms/HermesFormFields";
import { OpenClawFormFields } from "@/components/providers/forms/OpenClawFormFields";
import { generateUUID } from "@/utils/uuid";
import { createTestQueryClient } from "../utils/testQueryClient";
import { UUID_V4_RE, hideRandomUUID } from "../utils/hideRandomUUID";

vi.mock("@/lib/api/providers", () => ({
  providersApi: {
    getClaudeDesktopDefaultRoutes: () => Promise.resolve([]),
  },
}));

/** The field components read react-hook-form context, as inside ProviderForm. */
function WithForm({ children }: { children: ReactNode }) {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
}

describe("forms without crypto.randomUUID (CCS-241)", () => {
  let restore: () => void;

  beforeEach(() => {
    restore = hideRandomUUID();
  });

  afterEach(() => {
    restore();
  });

  it("generateUUID falls back to getRandomValues", () => {
    expect(globalThis.crypto.randomUUID).toBeUndefined();
    expect(generateUUID()).toMatch(UUID_V4_RE);
  });

  it("ClaudeDesktopProviderForm renders its model routes", () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ClaudeDesktopProviderForm
          submitLabel="save"
          onSubmit={vi.fn()}
          onCancel={vi.fn()}
          initialData={{
            name: "Proxy Provider",
            settingsConfig: {
              env: {
                ANTHROPIC_BASE_URL: "https://api.example.com",
                ANTHROPIC_AUTH_TOKEN: "sk-test",
              },
            },
            meta: {
              claudeDesktopMode: "proxy",
              claudeDesktopModelRoutes: {
                "claude-old": { model: "upstream-old" },
              },
            },
          }}
        />
      </QueryClientProvider>,
    );

    // Route rows get their React keys from generateUUID during init.
    expect(screen.getAllByDisplayValue("upstream-old").length).toBeGreaterThan(
      0,
    );
  });

  it("HermesFormFields renders model rows and adds one", () => {
    const onModelsChange = vi.fn();
    render(
      <WithForm>
        <HermesFormFields
          baseUrl="https://api.example.com/v1"
          onBaseUrlChange={vi.fn()}
          apiKey="sk-test"
          onApiKeyChange={vi.fn()}
          shouldShowApiKeyLink={false}
          websiteUrl=""
          apiMode="chat_completions"
          onApiModeChange={vi.fn()}
          models={[{ id: "model-a", name: "Model A" }]}
          onModelsChange={onModelsChange}
          rateLimitDelay={undefined}
          onRateLimitDelayChange={vi.fn()}
        />
      </WithForm>,
    );

    expect(screen.getByDisplayValue("model-a")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /添加模型/ }));
    expect(onModelsChange).toHaveBeenCalledTimes(1);
  });

  it("OpenClawFormFields renders model rows and adds one", () => {
    const onModelsChange = vi.fn();
    render(
      <WithForm>
        <OpenClawFormFields
          baseUrl="https://api.example.com/v1"
          onBaseUrlChange={vi.fn()}
          apiKey="sk-test"
          onApiKeyChange={vi.fn()}
          shouldShowApiKeyLink={false}
          websiteUrl=""
          api="openai-completions"
          onApiChange={vi.fn()}
          models={[{ id: "model-a", name: "Model A" }]}
          onModelsChange={onModelsChange}
          userAgent={false}
          onUserAgentChange={vi.fn()}
        />
      </WithForm>,
    );

    expect(screen.getByDisplayValue("model-a")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /添加模型/ }));
    expect(onModelsChange).toHaveBeenCalledTimes(1);
  });
});

describe("crypto.randomUUID call sites (CCS-241)", () => {
  // Same check as `rg 'crypto\.randomUUID' src`: every other caller must use
  // generateUUID(), which falls back to getRandomValues.
  it("only src/utils/uuid.ts mentions crypto.randomUUID", () => {
    const srcDir = path.resolve(__dirname, "../../src");
    const offenders: string[] = [];
    const walk = (dir: string) => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) walk(full);
        else if (
          /\.(ts|tsx)$/.test(entry.name) &&
          /crypto\.randomUUID/.test(fs.readFileSync(full, "utf8"))
        ) {
          offenders.push(path.relative(srcDir, full).split(path.sep).join("/"));
        }
      }
    };
    walk(srcDir);
    expect(offenders).toEqual(["utils/uuid.ts"]);
  });
});
