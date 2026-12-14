import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import { createTestQueryClient } from "../utils/testQueryClient";

// Full ProviderForm renders are slow under a loaded test run.
vi.setConfig({ testTimeout: 20_000 });

/**
 * CCS-182: the half-filled Add form must survive a trip to the Universal tab,
 * and Escape must not silently discard a dirty form.
 */

vi.mock("@/components/JsonEditor", () => ({
  default: ({ value }: { value: string }) => (
    <textarea data-testid="json-editor" value={value} readOnly />
  ),
}));

vi.mock("@/components/universal", () => ({
  UniversalProviderPanel: () => <div>universal-panel</div>,
}));

vi.mock("@/lib/query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query")>();
  return {
    ...actual,
    useSettingsQuery: () => ({ data: { commonConfigConfirmed: true } }),
  };
});

async function renderDialog() {
  const onOpenChange = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <AddProviderDialog
        open
        onOpenChange={onOpenChange}
        appId="claude"
        onSubmit={vi.fn()}
      />
    </QueryClientProvider>,
  );
  await waitFor(() =>
    expect(document.querySelector('input[name="name"]')).not.toBeNull(),
  );
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
  return { onOpenChange };
}

const nameInput = () =>
  document.querySelector<HTMLInputElement>('input[name="name"]')!;
const apiKeyInput = () => document.getElementById("apiKey") as HTMLInputElement;

function fillNameAndKey() {
  fireEvent.change(nameInput(), { target: { value: "My provider" } });
  fireEvent.change(apiKeyInput(), { target: { value: "sk-test" } });
}

const pressEscape = (target: Element) =>
  fireEvent.keyDown(target, { key: "Escape" });

describe("AddProviderDialog unsaved changes (CCS-182)", () => {
  it("keeps name and API key after switching to Universal and back", async () => {
    await renderDialog();
    fillNameAndKey();

    fireEvent.mouseDown(
      screen.getByRole("tab", { name: /provider\.tabUniversal/ }),
    );
    expect(await screen.findByText("universal-panel")).toBeInTheDocument();

    fireEvent.mouseDown(screen.getByRole("tab", { name: /tabProvider/ }));

    expect(nameInput().value).toBe("My provider");
    expect(apiKeyInput().value).toBe("sk-test");
  });

  it("asks before discarding a dirty form when Escape is pressed on a button", async () => {
    const { onOpenChange } = await renderDialog();
    fillNameAndKey();

    const button = screen.getByRole("button", { name: "common.cancel" });
    button.focus();
    pressEscape(button);

    expect(onOpenChange).not.toHaveBeenCalled();
    expect(await screen.findByText("Discard changes?")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(onOpenChange).not.toHaveBeenCalled();
    expect(nameInput().value).toBe("My provider");

    pressEscape(button);
    fireEvent.click(await screen.findByRole("button", { name: "Discard" }));
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("treats clicking a preset card as an edit", async () => {
    const { onOpenChange } = await renderDialog();
    fireEvent.click(await screen.findByRole("button", { name: /AiHubMix/ }));

    pressEscape(document.body);

    expect(onOpenChange).not.toHaveBeenCalled();
    expect(await screen.findByText("Discard changes?")).toBeInTheDocument();
  });

  it("closes a pristine form on Escape immediately", async () => {
    const { onOpenChange } = await renderDialog();

    pressEscape(document.body);

    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(screen.queryByText("Discard changes?")).toBeNull();
  });
  it("does not prompt after only focusing or clicking a field or its label", async () => {
    const { onOpenChange } = await renderDialog();
    fireEvent.focus(nameInput());
    fireEvent.click(nameInput());
    fireEvent.click(apiKeyInput());
    const label = document.querySelector("label");
    if (label) fireEvent.click(label);

    pressEscape(document.body);

    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(screen.queryByText("Discard changes?")).toBeNull();
  });

  it("asks before discarding when the footer Cancel is clicked on a dirty form", async () => {
    const { onOpenChange } = await renderDialog();
    fillNameAndKey();

    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    expect(onOpenChange).not.toHaveBeenCalled();
    expect(await screen.findByText("Discard changes?")).toBeInTheDocument();
  });

  it("closes a pristine form from the footer Cancel immediately", async () => {
    const { onOpenChange } = await renderDialog();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});

describe("ProviderForm dirty tracking (CCS-182 follow-up)", () => {
  it("does not count show/hide key, focus or label clicks as edits", async () => {
    const onDirtyChange = vi.fn();
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderForm
          appId="claude"
          providerId="p1"
          submitLabel="save"
          onSubmit={vi.fn()}
          onCancel={vi.fn()}
          onDirtyChange={onDirtyChange}
          initialData={{
            name: "Existing",
            settingsConfig: {
              env: {
                ANTHROPIC_AUTH_TOKEN: "sk-existing",
                ANTHROPIC_BASE_URL: "https://api.example.com",
              },
            },
          }}
        />
      </QueryClientProvider>,
    );
    const toggle = await screen.findByRole("button", {
      name: "apiKeyInput.show",
    });
    fireEvent.click(toggle);
    fireEvent.focus(apiKeyInput());
    fireEvent.click(apiKeyInput());
    fireEvent.click(nameInput());
    fireEvent.click(document.querySelector('label[for="apiKey"]')!);
    expect(onDirtyChange).not.toHaveBeenCalled();

    fireEvent.change(nameInput(), { target: { value: "Renamed" } });
    expect(onDirtyChange).toHaveBeenCalledWith(true);
  });
});
