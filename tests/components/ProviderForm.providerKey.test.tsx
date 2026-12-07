import { screen, waitFor } from "@testing-library/react";
import { delay, http } from "msw";
import { toast } from "sonner";
import { describe, expect, it, vi } from "vitest";
import { server } from "../msw/server";
import { setLiveProviderIds } from "../msw/state";
import {
  byId,
  changeValue,
  clickSubmit,
  failOnUnhandledRequests,
  getSubmittedPayload,
  nameInput,
  registerProviderFormHandlers,
  renderProviderForm,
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

type AdditiveApp = "opencode" | "openclaw" | "hermes";

const MESSAGES: Record<
  AdditiveApp,
  { required: string; invalid: string; duplicate: string }
> = {
  opencode: {
    required: "opencode.providerKeyRequired",
    invalid: "opencode.providerKeyInvalid",
    duplicate: "opencode.providerKeyDuplicate",
  },
  openclaw: {
    required: "openclaw.providerKeyRequired",
    invalid: "openclaw.providerKeyInvalid",
    duplicate: "openclaw.providerKeyDuplicate",
  },
  hermes: {
    required: "hermes.form.providerKeyRequired",
    invalid: "hermes.form.providerKeyInvalid",
    duplicate: "hermes.form.providerKeyDuplicate",
  },
};

const LIVE_IDS_COMMAND: Record<AdditiveApp, string> = {
  opencode: "get_opencode_live_provider_ids",
  openclaw: "get_openclaw_live_provider_ids",
  hermes: "get_hermes_live_provider_ids",
};

const APPS = ["opencode", "openclaw", "hermes"] as const;

const expectRejected = async (
  onSubmit: ReturnType<typeof renderProviderForm>["onSubmit"],
  message: string,
) => {
  await waitFor(() => expect(toast.error).toHaveBeenCalledWith(message));
  expect(toast.error).toHaveBeenCalledTimes(1);
  expect(onSubmit).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
};

describe("ProviderForm provider key validation", () => {
  describe.each(APPS)("%s", (appId) => {
    it("rejects an empty provider key", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId,
      });
      await waitForReady();

      changeValue(nameInput(container), "Relay");
      await clickSubmit(user);

      await expectRejected(onSubmit, MESSAGES[appId].required);
    });

    it("rejects a malformed provider key", async () => {
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId,
      });
      await waitForReady();

      changeValue(byId(container, `${appId}-key`), "bad-");
      changeValue(nameInput(container), "Relay");
      await clickSubmit(user);

      await expectRejected(onSubmit, MESSAGES[appId].invalid);
    });

    it("rejects a duplicate provider key", async () => {
      setLiveProviderIds(appId, ["taken-key"]);
      const { container, user, onSubmit, waitForReady } = renderProviderForm({
        appId,
      });
      await waitForReady();

      changeValue(byId(container, `${appId}-key`), "taken-key");
      changeValue(nameInput(container), "Relay");
      await clickSubmit(user);

      await expectRejected(onSubmit, MESSAGES[appId].duplicate);
    });

    it("rejects saving while the key lock state is still loading", async () => {
      registerProviderFormHandlers();
      server.use(
        http.post(`http://tauri.local/${LIVE_IDS_COMMAND[appId]}`, () =>
          delay("infinite"),
        ),
      );
      const { container, user, onSubmit } = renderProviderForm({
        appId,
        providerId: "existing-key",
        initialData: { name: "Existing", settingsConfig: {} },
      });

      await waitFor(() =>
        expect(byId(container, `${appId}-key`)).toBeDisabled(),
      );
      await clickSubmit(user);

      await expectRejected(onSubmit, "正在加载供应商标识状态，请稍后再试");
    });
  });

  it("skips provider key validation for OMO providers", async () => {
    const { container, user, onSubmit, waitForReady } = renderProviderForm({
      appId: "opencode",
      providerId: "omo-1234",
      initialData: {
        name: "OMO",
        settingsConfig: {},
        category: "omo",
      },
    });
    await waitForReady();

    expect(container.querySelector("#opencode-key")).toBeNull();
    await clickSubmit(user);

    const { payload } = await getSubmittedPayload(onSubmit);
    expect(payload.providerKey).toBeUndefined();
    expect(toast.error).not.toHaveBeenCalled();
  });
});
