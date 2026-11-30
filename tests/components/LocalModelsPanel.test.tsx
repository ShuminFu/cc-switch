import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import {
  LocalModelsPanel,
  supportsLocalModels,
} from "@/components/providers/LocalModelsPanel";
import { SecureStorageSettings } from "@/components/settings/SecureStorageSettings";
import { mockCommand } from "../utils/mockCommand";
import { createQueryWrapper } from "../utils/queryWrapper";

const servers = [
  {
    runtime: "ollama",
    label: "Ollama",
    baseUrl: "http://127.0.0.1:11434",
    models: ["llama3.2", "qwen2.5"],
    latencyMs: 3,
  },
  {
    runtime: "lmstudio",
    label: "LM Studio",
    baseUrl: "http://127.0.0.1:1234",
    models: [],
    latencyMs: 5,
  },
];

describe("LocalModelsPanel (PL-07)", () => {
  it("is only offered for apps that can use local models", () => {
    expect(supportsLocalModels("claude")).toBe(true);
    expect(supportsLocalModels("codex")).toBe(true);
    expect(supportsLocalModels("gemini")).toBe(false);
    const { wrapper } = createQueryWrapper();
    const { container } = render(<LocalModelsPanel appId="gemini" />, {
      wrapper,
    });
    expect(container).toBeEmptyDOMElement();
  });

  it("lists detected servers and creates a provider in one click", async () => {
    mockCommand("discover_local_models", servers);
    const added = mockCommand("add_local_model_provider", {
      id: "x",
      name: "Ollama · qwen2.5",
      settingsConfig: {},
    });
    const onCreated = vi.fn();
    const { wrapper } = createQueryWrapper();
    render(<LocalModelsPanel appId="claude" onCreated={onCreated} />, {
      wrapper,
    });

    expect(await screen.findByText("Ollama")).toBeInTheDocument();
    expect(screen.getByText("localModels.noModels")).toBeInTheDocument();
    expect(screen.getByText("localModels.claudeProxyHint")).toBeInTheDocument();

    await userEvent.selectOptions(
      screen.getByLabelText("localModels.model"),
      "qwen2.5",
    );
    await userEvent.click(
      screen.getByRole("button", { name: "localModels.add" }),
    );

    await waitFor(() => expect(onCreated).toHaveBeenCalled());
    expect(added[0]).toEqual({
      app: "claude",
      runtime: "ollama",
      baseUrl: "http://127.0.0.1:11434",
      model: "qwen2.5",
    });
  });

  it("explains where it looked when nothing runs", async () => {
    mockCommand("discover_local_models", []);
    const { wrapper } = createQueryWrapper();
    render(<LocalModelsPanel appId="codex" />, { wrapper });
    expect(await screen.findByText("localModels.none")).toBeInTheDocument();
  });
});

describe("SecureStorageSettings in portable mode (PL-09)", () => {
  it("shows the portable notice instead of the generic reason", async () => {
    mockCommand("get_secure_storage_status", {
      enabled: true,
      available: false,
      reason: "portable",
    });
    const { wrapper } = createQueryWrapper();
    render(<SecureStorageSettings />, { wrapper });
    expect(
      await screen.findByText("settings.secureStorage.portable"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("settings.secureStorage.unavailable"),
    ).not.toBeInTheDocument();
  });
});
