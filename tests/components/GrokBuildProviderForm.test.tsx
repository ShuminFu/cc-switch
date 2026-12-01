import { memo } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { parse as parseToml } from "smol-toml";
import { describe, expect, it, vi } from "vitest";
import { GrokBuildProviderForm } from "@/components/providers/forms/GrokBuildProviderForm";
import { GROK_BUILD_TOML_SYNC_DELAY_MS } from "@/components/providers/forms/useGrokBuildFormState";
import { updateGrokBuildConfig } from "@/utils/grokBuildConfig";

// Counts how often the raw TOML editor re-renders (the real one is memoized
// the same way, so this mirrors how often CodeMirror would be updated).
let rawEditorRenders = 0;

vi.mock("@/components/JsonEditor", () => ({
  default: memo(
    ({
      value,
      onChange,
    }: {
      value: string;
      onChange: (value: string) => void;
    }) => {
      rawEditorRenders += 1;
      return (
        <textarea
          aria-label="raw-config"
          value={value}
          onChange={(event) => onChange(event.target.value)}
        />
      );
    },
  ),
}));

vi.mock("@/utils/grokBuildConfig", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/utils/grokBuildConfig")>();
  return {
    ...actual,
    updateGrokBuildConfig: vi.fn(actual.updateGrokBuildConfig),
  };
});

describe("GrokBuildProviderForm", () => {
  it("offers Codex-compatible provider presets and applies one", async () => {
    const user = userEvent.setup();
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );

    await user.click(screen.getByRole("button", { name: /PatewayAI/ }));

    const baseUrlInput =
      container.querySelector<HTMLInputElement>("#codexBaseUrl");
    const nameInput =
      container.querySelector<HTMLInputElement>('input[name="name"]');
    expect(baseUrlInput?.value).toBe("https://api.pateway.ai/v1");
    expect(nameInput?.value).toBe("PatewayAI");
  });

  it("submits a complete config.toml payload with Grok defaults", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    const nameInput =
      container.querySelector<HTMLInputElement>('input[name="name"]');
    const baseUrlInput =
      container.querySelector<HTMLInputElement>("#codexBaseUrl");
    expect(nameInput).not.toBeNull();
    expect(baseUrlInput).not.toBeNull();

    fireEvent.change(nameInput!, { target: { value: "Example Relay" } });
    fireEvent.change(baseUrlInput!, {
      target: { value: "https://relay.example.com/v1" },
    });
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "secret-key" },
    });
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    const submitted = onSubmit.mock.calls[0][0];
    expect(submitted.icon).toBe("");
    const settings = JSON.parse(submitted.settingsConfig);
    const config = parseToml(settings.config) as any;

    expect(config.models.default).toBe("grok-4.5");
    expect(config.model["grok-4.5"]).toEqual({
      model: "grok-4.5",
      base_url: "https://relay.example.com/v1",
      name: "Example Relay",
      api_key: "secret-key",
      api_backend: "responses",
      context_window: 500000,
    });
  });

  it("keeps every character of a key typed quickly and submitted at once", async () => {
    const onSubmit = vi.fn();
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );
    const key = "sk-fastaddcheck0123456789";
    const baseUrl = "https://relay.example.com/v1";
    const model = "grok-upstream-fast";
    fireEvent.change(container.querySelector('input[name="name"]')!, {
      target: { value: "Fast Relay" },
    });
    // One change event per character, as fast typing produces them.
    const typeInto = (input: Element, text: string) => {
      for (let i = 1; i <= text.length; i++) {
        fireEvent.change(input, { target: { value: text.slice(0, i) } });
      }
    };
    typeInto(container.querySelector("#codexBaseUrl")!, baseUrl);
    typeInto(container.querySelector("#codexDefaultModel")!, model);
    typeInto(screen.getByLabelText("API Key"), key);
    // Submit before the raw TOML has caught up with the fields.
    expect(
      (screen.getByLabelText("raw-config") as HTMLTextAreaElement).value,
    ).not.toContain(key);
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const config = parseToml(
      JSON.parse(onSubmit.mock.calls[0][0].settingsConfig).config,
    ) as any;
    expect(config.model["grok-4.5"]).toMatchObject({
      api_key: key,
      base_url: baseUrl,
      model,
      name: "Fast Relay",
    });
  });

  it("does not rebuild the TOML per keystroke, only once typing pauses", async () => {
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );
    const rawConfig = screen.getByLabelText(
      "raw-config",
    ) as HTMLTextAreaElement;
    const input = screen.getByLabelText("API Key");
    const key = "sk-fastaddcheck0123456789";
    vi.mocked(updateGrokBuildConfig).mockClear();
    rawEditorRenders = 0;

    for (let i = 1; i <= key.length; i++) {
      fireEvent.change(input, { target: { value: key.slice(0, i) } });
    }
    // Before the fix: one TOML parse + stringify and one editor update per
    // keystroke (25 each here).
    expect(updateGrokBuildConfig).not.toHaveBeenCalled();
    expect(rawEditorRenders).toBe(0);
    expect(rawConfig.value).not.toContain(key);

    await waitFor(() => expect(rawConfig.value).toContain(key));
    expect(updateGrokBuildConfig).toHaveBeenCalledTimes(1);
    expect(rawEditorRenders).toBe(1);
  });

  it("does not let a pending field sync overwrite a raw TOML edit", async () => {
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );
    // QA-12: the debounce runs on fake timers, not 300 ms of wall clock.
    vi.useFakeTimers();
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "typed-in-field" },
    });
    const edited = `[models]
default = "grok-4.5"

[model."grok-4.5"]
model = "grok-4.5"
base_url = "https://raw.example.com/v1"
name = "Raw Relay"
api_key = "typed-in-toml"
api_backend = "responses"
context_window = 500000
`;
    fireEvent.change(screen.getByLabelText("raw-config"), {
      target: { value: edited },
    });
    try {
      act(() => {
        vi.advanceTimersByTime(GROK_BUILD_TOML_SYNC_DELAY_MS + 50);
      });
    } finally {
      vi.useRealTimers();
    }
    expect(
      (screen.getByLabelText("raw-config") as HTMLTextAreaElement).value,
    ).toBe(edited);
    expect((screen.getByLabelText("API Key") as HTMLInputElement).value).toBe(
      "typed-in-toml",
    );
  });

  it("maps Chat Completions presets into Grok api_backend", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    await user.click(screen.getByRole("button", { name: /BytePlus/ }));
    await user.type(screen.getByLabelText("API Key"), "secret-key");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    const submitted = onSubmit.mock.calls[0][0];
    const settings = JSON.parse(submitted.settingsConfig);
    const config = parseToml(settings.config) as any;
    expect(submitted.meta.apiFormat).toBe("openai_chat");
    expect(config.model[config.models.default].api_backend).toBe(
      "chat_completions",
    );
  });

  it("renders localized validation feedback for malformed TOML", async () => {
    const onSubmit = vi.fn();
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    fireEvent.change(screen.getByLabelText("raw-config"), {
      target: { value: "[models" },
    });

    expect(screen.getByText("grokBuild.invalidToml")).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("loads edit-mode values and does not resubmit stale custom endpoints", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const config = `[models]
default = "existing-profile"

[model."existing-profile"]
model = "grok-upstream"
base_url = "https://existing.example.com/v1"
name = "Existing Relay"
api_key = "existing-key"
api_backend = "responses"
context_window = 250000
`;
    const { container } = render(
      <GrokBuildProviderForm
        providerId="existing-provider"
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
        initialData={{
          name: "Existing Relay",
          settingsConfig: { config },
          meta: {
            custom_endpoints: {
              "https://deleted.example.com/v1": {
                url: "https://deleted.example.com/v1",
                addedAt: 1,
              },
            },
          },
        }}
      />,
    );

    expect(
      container.querySelector<HTMLInputElement>("#grokbuild-profile")?.value,
    ).toBe("existing-profile");
    expect(
      container.querySelector<HTMLInputElement>("#codexBaseUrl")?.value,
    ).toBe("https://existing.example.com/v1");

    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit.mock.calls[0][0].meta.custom_endpoints).toBeUndefined();
  });
});
