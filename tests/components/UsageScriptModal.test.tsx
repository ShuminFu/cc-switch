import type { ReactNode } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import UsageScriptModal from "@/components/UsageScriptModal";
import type { AppId } from "@/lib/api";
import { usageKeys, usageScriptKeys } from "@/lib/query/keys";
import type { Provider, UsageResult, UsageScript } from "@/types";
import { server } from "../msw/server";
import { mockInvokeError } from "../msw/unhandledInvokes";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn() },
}));

// CodeMirror is irrelevant to the save payload; keep the editor a textarea.
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (v: string) => void;
  }) => (
    <textarea
      data-testid="script-editor"
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ),
}));

const SECRET_FIELDS = [
  "accessKeyId",
  "secretAccessKey",
  "teamOrganizationId",
  "teamProjectId",
] as const;

let credentialRequests: unknown[] = [];
let resolvedCredentials = {
  apiKey: "sk-live",
  baseUrl: "https://api.example.com",
};

beforeEach(() => {
  credentialRequests = [];
  resolvedCredentials = {
    apiKey: "sk-live",
    baseUrl: "https://api.example.com",
  };
  server.use(
    http.post(
      "http://tauri.local/resolve_usage_credentials",
      async ({ request }) => {
        credentialRequests.push(await request.json());
        return HttpResponse.json(resolvedCredentials);
      },
    ),
  );
});

const makeProvider = (
  usageScript?: Partial<UsageScript>,
  overrides: Partial<Provider> = {},
): Provider => ({
  id: "p1",
  name: "Test Provider",
  settingsConfig: {
    env: {
      ANTHROPIC_BASE_URL: "https://api.example.com",
      ANTHROPIC_AUTH_TOKEN: "sk-live",
    },
  },
  ...overrides,
  meta: {
    ...overrides.meta,
    ...(usageScript
      ? {
          usage_script: {
            enabled: true,
            language: "javascript",
            code: "",
            timeout: 10,
            ...usageScript,
          } as UsageScript,
        }
      : {}),
  },
});

function renderModal(provider: Provider, appId: AppId = "claude") {
  const onSave = vi.fn<(script: UsageScript) => void>();
  const onClose = vi.fn();
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  render(
    <UsageScriptModal
      provider={provider}
      appId={appId}
      isOpen
      onClose={onClose}
      onSave={onSave}
    />,
    { wrapper },
  );
  return { onSave, onClose, client };
}

const pick = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));

async function save(onSave: ReturnType<typeof vi.fn>) {
  await screen.findByRole("button", { name: /usageScript.saveConfig/ });
  pick("usageScript.saveConfig");
  expect(onSave).toHaveBeenCalledTimes(1);
  return onSave.mock.calls[0][0] as UsageScript;
}

const VALID_CODE = "({ extractor: () => { return {}; } })";

const volcengineScript: Partial<UsageScript> = {
  templateType: "token_plan",
  codingPlanProvider: "volcengine",
  accessKeyId: "AKLT-test",
  secretAccessKey: "secret-test",
};

describe("UsageScriptModal save payloads (CCS-198)", () => {
  it("resolves credentials through the backend command", async () => {
    const provider = makeProvider({
      templateType: "general",
      code: VALID_CODE,
    });
    const { onSave } = renderModal(provider);
    await save(onSave);
    expect(credentialRequests).toEqual([
      { app: "claude", settingsConfig: provider.settingsConfig },
    ]);
  });

  it.each([
    ["usageScript.templateGeneral", "general"],
    ["usageScript.templateNewAPI", "newapi"],
    ["usageScript.templateCustom", "custom"],
    ["usageScript.templateBalance", "balance"],
  ])(
    "switching from Token Plan (volcengine) to %s drops the AK/SK",
    async (button, templateType) => {
      const { onSave } = renderModal(makeProvider(volcengineScript));
      await screen.findByRole("button", { name: button });
      pick(button);
      const payload = await save(onSave);
      expect(payload.templateType).toBe(templateType);
      for (const field of SECRET_FIELDS) {
        expect(payload).not.toHaveProperty(field);
      }
      expect(payload).not.toHaveProperty("codingPlanProvider");
    },
  );

  it("switching volcengine to another plan provider drops the AK/SK", async () => {
    const { onSave } = renderModal(makeProvider(volcengineScript));
    await screen.findByRole("button", { name: "Kimi For Coding" });
    pick("Kimi For Coding");
    const payload = await save(onSave);
    expect(payload).toMatchObject({
      templateType: "token_plan",
      codingPlanProvider: "kimi",
    });
    for (const field of SECRET_FIELDS) {
      expect(payload).not.toHaveProperty(field);
    }
  });

  it("switching from Zhipu team to General drops the team ids", async () => {
    const { onSave } = renderModal(
      makeProvider({
        templateType: "token_plan",
        codingPlanProvider: "zhipu_team",
        teamOrganizationId: "org-1",
        teamProjectId: "proj-1",
      }),
    );
    await screen.findByRole("button", { name: "usageScript.templateGeneral" });
    pick("usageScript.templateGeneral");
    const payload = await save(onSave);
    for (const field of SECRET_FIELDS) {
      expect(payload).not.toHaveProperty(field);
    }
  });

  it("Token Plan (volcengine) keeps its own AK/SK", async () => {
    const { onSave } = renderModal(makeProvider(volcengineScript));
    const payload = await save(onSave);
    expect(payload).toMatchObject({
      templateType: "token_plan",
      codingPlanProvider: "volcengine",
      accessKeyId: "AKLT-test",
      secretAccessKey: "secret-test",
    });
  });

  it("Token Plan (zhipu team) keeps the typed team ids", async () => {
    const { onSave } = renderModal(
      makeProvider({ templateType: "token_plan", codingPlanProvider: "kimi" }),
    );
    await screen.findByRole("button", { name: "Zhipu GLM Team (智谱团队)" });
    pick("Zhipu GLM Team (智谱团队)");
    fireEvent.change(document.getElementById("usage-zhipu-team-org")!, {
      target: { value: "org-9" },
    });
    fireEvent.change(document.getElementById("usage-zhipu-team-project")!, {
      target: { value: "proj-9" },
    });
    const payload = await save(onSave);
    expect(payload).toMatchObject({
      templateType: "token_plan",
      codingPlanProvider: "zhipu_team",
      teamOrganizationId: "org-9",
      teamProjectId: "proj-9",
    });
    expect(payload).not.toHaveProperty("accessKeyId");
  });

  it("General saves its API key and base URL, and its script", async () => {
    const { onSave } = renderModal(makeProvider({ templateType: "custom" }));
    await screen.findByRole("button", { name: "usageScript.templateGeneral" });
    pick("usageScript.templateGeneral");
    fireEvent.change(document.getElementById("usage-api-key")!, {
      target: { value: "sk-override" },
    });
    fireEvent.change(document.getElementById("usage-base-url")!, {
      target: { value: "https://other.example.com" },
    });
    const payload = await save(onSave);
    expect(payload).toMatchObject({
      templateType: "general",
      apiKey: "sk-override",
      baseUrl: "https://other.example.com",
    });
    expect(payload.code).toContain("{{baseUrl}}");
  });

  it("New API saves its base URL, access token and user id only", async () => {
    const { onSave } = renderModal(
      makeProvider({
        templateType: "general",
        apiKey: "sk-general",
      }),
    );
    await screen.findByRole("button", { name: "usageScript.templateNewAPI" });
    pick("usageScript.templateNewAPI");
    fireEvent.change(document.getElementById("usage-newapi-base-url")!, {
      target: { value: "https://newapi.example.com" },
    });
    fireEvent.change(document.getElementById("usage-access-token")!, {
      target: { value: "tok" },
    });
    fireEvent.change(document.getElementById("usage-user-id")!, {
      target: { value: "42" },
    });
    const payload = await save(onSave);
    expect(payload).toMatchObject({
      templateType: "newapi",
      baseUrl: "https://newapi.example.com",
      accessToken: "tok",
      userId: "42",
    });
    expect(payload).not.toHaveProperty("apiKey");
  });

  it("Custom saves the edited script and no credentials", async () => {
    const { onSave } = renderModal(
      makeProvider({ templateType: "newapi", accessToken: "tok", userId: "1" }),
    );
    await screen.findByRole("button", { name: "usageScript.templateCustom" });
    pick("usageScript.templateCustom");
    fireEvent.change(screen.getByTestId("script-editor"), {
      target: { value: "({ extractor: () => { return {}; } })" },
    });
    const payload = await save(onSave);
    expect(payload.templateType).toBe("custom");
    expect(payload.code).toBe("({ extractor: () => { return {}; } })");
    expect(payload).not.toHaveProperty("accessToken");
    expect(payload).not.toHaveProperty("userId");
  });

  it("Balance is inferred from the resolved base URL and saved", async () => {
    resolvedCredentials = {
      apiKey: "sk-ds",
      baseUrl: "https://api.deepseek.com",
    };
    const { onSave } = renderModal(makeProvider({ templateType: undefined }));
    const payload = await save(onSave);
    expect(payload.templateType).toBe("balance");
  });

  it("GitHub Copilot providers only offer and save the Copilot template", async () => {
    const { onSave } = renderModal(
      makeProvider(
        { accessKeyId: "stale" },
        { meta: { providerType: "github_copilot" } },
      ),
    );
    await screen.findByRole("button", { name: "usageScript.templateCopilot" });
    expect(
      screen.queryByRole("button", { name: "usageScript.templateGeneral" }),
    ).toBeNull();
    const payload = await save(onSave);
    expect(payload.templateType).toBe("github_copilot");
    expect(payload).not.toHaveProperty("accessKeyId");
  });

  it("official providers save the official subscription template", async () => {
    resolvedCredentials = { apiKey: "", baseUrl: "" };
    const { onSave } = renderModal(
      makeProvider(
        { templateType: "official_subscription" },
        { category: "official", settingsConfig: { env: {} } },
      ),
    );
    await screen.findByRole("button", {
      name: "usageScript.templateOfficialSubscription",
    });
    const payload = await save(onSave);
    expect(payload.templateType).toBe("official_subscription");
  });

  it("still opens when credential resolution fails", async () => {
    mockInvokeError("resolve_usage_credentials", "boom");
    const { onSave } = renderModal(
      makeProvider({ templateType: "general", code: VALID_CODE }),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "usageScript.templateGeneral" }),
      ).toBeInTheDocument(),
    );
    const payload = await save(onSave);
    expect(payload.templateType).toBe("general");
  });
});

describe("UsageScriptModal test run (CCS-292)", () => {
  it("stores a successful result under the usageScript key", async () => {
    const result: UsageResult = {
      success: true,
      data: [{ planName: "Pro", remaining: 12, unit: "USD" }],
    };
    server.use(
      http.post("http://tauri.local/testUsageScript", () =>
        HttpResponse.json(result),
      ),
    );
    const { client } = renderModal(
      makeProvider({ templateType: "general", code: VALID_CODE }),
    );

    fireEvent.click(
      await screen.findByRole("button", { name: /usageScript.testScript/ }),
    );

    await waitFor(() =>
      expect(
        client.getQueryData(usageScriptKeys.byProvider("p1", "claude")),
      ).toEqual(result),
    );
    // Nothing under the dashboard root, where the key used to live.
    expect(
      client.getQueryData([...usageKeys.all, "p1", "claude"]),
    ).toBeUndefined();
  });
});
