/**
 * CCS-1106: typing in a Grok Build field must not serialize config.toml on
 * every keystroke.
 */
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { GrokBuildProviderForm } from "@/components/providers/forms/GrokBuildProviderForm";

const stringifySpy = vi.hoisted(() => vi.fn());

vi.mock("smol-toml", async (importOriginal) => {
  const actual = await importOriginal<typeof import("smol-toml")>();
  return {
    ...actual,
    stringify: (...args: Parameters<typeof actual.stringify>) => {
      stringifySpy();
      return actual.stringify(...args);
    },
  };
});

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="raw-config"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

describe("GrokBuildProviderForm TOML serialization (CCS-1106)", () => {
  it("stringifies at most twice while a 10-character key is typed", async () => {
    const user = userEvent.setup();
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={vi.fn()}
        onCancel={() => {}}
      />,
    );
    const raw = screen.getByLabelText("raw-config") as HTMLTextAreaElement;
    stringifySpy.mockClear();

    await user.type(screen.getByLabelText("API Key"), "0123456789");
    await waitFor(() => expect(raw.value).toContain('api_key = "0123456789"'));

    expect(stringifySpy.mock.calls.length).toBeGreaterThanOrEqual(1);
    expect(stringifySpy.mock.calls.length).toBeLessThanOrEqual(2);
  });

  it("writes pending field edits before submitting", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );
    await user.type(
      container.querySelector<HTMLInputElement>('input[name="name"]')!,
      "Relay",
    );
    await user.type(
      container.querySelector<HTMLInputElement>("#codexBaseUrl")!,
      "https://relay.example.com/v1",
    );
    await user.type(screen.getByLabelText("API Key"), "k");
    // Submitted right away, before the debounce fires.
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const config = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig).config;
    expect(config).toContain('api_key = "k"');
  });
});
