import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactElement } from "react";
import { describe, expect, it, vi } from "vitest";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import { EditProviderDialog } from "@/components/providers/EditProviderDialog";
import type { Provider } from "@/types";
import { server } from "../msw/server";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";
import {
  byId,
  failOnUnhandledRequests,
  nameInput,
  registerProviderFormHandlers,
} from "./helpers/renderProviderForm";

vi.mock("@/components/JsonEditor", () => import("./helpers/jsonEditorMock"));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

failOnUnhandledRequests();

const DISCARD_TITLE = "provider.discardChangesTitle";

const renderWithClient = (ui: ReactElement) => {
  registerProviderFormHandlers();
  setSettings({ commonConfigConfirmed: true });
  const queryClient = createTestQueryClient();
  const user = userEvent.setup();
  const view = render(
    <QueryClientProvider client={queryClient}>{ui}</QueryClientProvider>,
  );
  const formReady = async () => {
    await waitFor(() => {
      expect(document.querySelector('input[name="name"]')).not.toBeNull();
      expect(queryClient.isFetching()).toBe(0);
    });
  };
  return { ...view, user, formReady };
};

const pressEscapeOutsideInputs = () => {
  act(() => {
    (document.activeElement as HTMLElement | null)?.blur();
  });
  fireEvent.keyDown(window, { key: "Escape" });
};

const discardDialog = () =>
  screen.queryByRole("dialog", { name: DISCARD_TITLE });

const relayProvider: Provider = {
  id: "relay",
  name: "Relay",
  category: "custom",
  settingsConfig: {
    env: {
      ANTHROPIC_AUTH_TOKEN: "sk-relay",
      ANTHROPIC_BASE_URL: "https://relay.example.com",
    },
  },
};

const renderEditDialog = () => {
  const onOpenChange = vi.fn();
  const onSubmit = vi.fn().mockResolvedValue(undefined);
  const view = renderWithClient(
    <EditProviderDialog
      open
      provider={relayProvider}
      onOpenChange={onOpenChange}
      onSubmit={onSubmit}
      appId="claude"
    />,
  );
  return { ...view, onOpenChange, onSubmit };
};

const renderAddDialog = () => {
  const onOpenChange = vi.fn();
  const onSubmit = vi.fn().mockResolvedValue(undefined);
  const view = renderWithClient(
    <AddProviderDialog
      open
      onOpenChange={onOpenChange}
      onSubmit={onSubmit}
      appId="claude"
    />,
  );
  return { ...view, onOpenChange, onSubmit };
};

const footerCancel = () =>
  screen.getByRole("button", { name: "common.cancel" });

describe("Edit provider panel discard guard", () => {
  it("asks before discarding typed edits on Escape", async () => {
    const { user, formReady, onOpenChange } = renderEditDialog();
    await formReady();

    await user.type(nameInput(document.body), " v2");
    pressEscapeOutsideInputs();

    const dialog = await screen.findByRole("dialog", { name: DISCARD_TITLE });
    expect(onOpenChange).not.toHaveBeenCalled();

    await user.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    await waitFor(() => expect(discardDialog()).not.toBeInTheDocument());
    expect(onOpenChange).not.toHaveBeenCalled();
    expect(nameInput(document.body)).toHaveValue("Relay v2");

    pressEscapeOutsideInputs();
    await user.click(
      within(
        await screen.findByRole("dialog", { name: DISCARD_TITLE }),
      ).getByRole("button", { name: "provider.discardChangesConfirm" }),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("closes at once when nothing was typed, despite mount-time normalization", async () => {
    const { formReady, onOpenChange } = renderEditDialog();
    await formReady();

    pressEscapeOutsideInputs();

    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(discardDialog()).not.toBeInTheDocument();
  });

  it("closes without confirmation after a successful save", async () => {
    const { user, formReady, onOpenChange, onSubmit } = renderEditDialog();
    await formReady();

    await user.type(nameInput(document.body), " v2");
    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(discardDialog()).not.toBeInTheDocument();
  });
});

describe("Add provider panel discard guard", () => {
  it("does not count choosing or searching presets as an edit", async () => {
    const { user, formReady, onOpenChange } = renderAddDialog();
    await formReady();

    await user.click(screen.getByRole("button", { name: /DeepSeek/ }));
    await user.click(
      screen.getAllByRole("button", { name: "Search provider presets" })[0],
    );
    await user.type(
      screen.getByRole("textbox", { name: "Search provider presets" }),
      "kimi",
    );
    await user.click(footerCancel());

    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(discardDialog()).not.toBeInTheDocument();
  });

  it("guards the footer Cancel button once an API key was typed", async () => {
    const { user, formReady, onOpenChange } = renderAddDialog();
    await formReady();

    await user.click(screen.getByRole("button", { name: /DeepSeek/ }));
    await user.type(byId(document.body, "apiKey"), "sk-typed");
    await user.click(footerCancel());

    expect(
      await screen.findByRole("dialog", { name: DISCARD_TITLE }),
    ).toBeInTheDocument();
    expect(onOpenChange).not.toHaveBeenCalled();
  });

  it("resets the dirty flag when the form unmounts on the Universal tab", async () => {
    server.use(
      http.post("http://tauri.local/get_universal_providers", () =>
        HttpResponse.json({}),
      ),
    );
    const { user, formReady, onOpenChange } = renderAddDialog();
    await formReady();

    await user.type(nameInput(document.body), "Typed");
    await user.click(
      screen.getByRole("tab", { name: "provider.tabUniversal" }),
    );
    await user.click(
      screen.getByRole("tab", { name: /provider\.tabProvider/ }),
    );
    await formReady();
    await user.click(footerCancel());

    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(discardDialog()).not.toBeInTheDocument();
  });
});
