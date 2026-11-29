import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { GeminiFormFields } from "@/components/providers/forms/GeminiFormFields";
import { Form } from "@/components/ui/form";

const modelFetch = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
const toastSuccess = vi.fn();
const toastInfo = vi.fn();

vi.mock("@/lib/api/model-fetch", () => modelFetch);

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    info: (...args: unknown[]) => toastInfo(...args),
    error: vi.fn(),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/providers/forms/EndpointSpeedTest", () => ({
  default: ({ appId, onClose }: { appId: string; onClose: () => void }) => (
    <div data-testid="speed-test" data-app={appId}>
      <button type="button" onClick={onClose}>
        close-speed-test
      </button>
    </div>
  ),
}));

type Props = ComponentProps<typeof GeminiFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function renderFields(overrides: Partial<Props> = {}) {
  const props: Props = {
    shouldShowApiKey: true,
    apiKey: "AIza-key",
    onApiKeyChange: vi.fn(),
    category: "third_party",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    shouldShowSpeedTest: true,
    baseUrl: "https://gemini.example",
    onBaseUrlChange: vi.fn(),
    isEndpointModalOpen: false,
    onEndpointModalToggle: vi.fn(),
    onCustomEndpointsChange: vi.fn(),
    autoSelect: false,
    onAutoSelectChange: vi.fn(),
    shouldShowModelField: true,
    model: "",
    onModelChange: vi.fn(),
    speedTestEndpoints: [],
    ...overrides,
  };
  render(
    <FormShell>
      <GeminiFormFields {...props} />
    </FormShell>,
  );
  return props;
}

describe("GeminiFormFields", () => {
  beforeEach(() => {
    modelFetch.fetchModelsForConfig.mockReset();
    modelFetch.showFetchModelsError.mockReset();
  });

  it("renders the API key, endpoint and model inputs", () => {
    const props = renderFields();
    expect(screen.getByDisplayValue("AIza-key")).toBeInTheDocument();
    const endpoint = screen.getByDisplayValue("https://gemini.example");
    fireEvent.change(endpoint, { target: { value: "https://other.example" } });
    expect(props.onBaseUrlChange).toHaveBeenCalledWith("https://other.example");

    fireEvent.change(screen.getByPlaceholderText("gemini-3.5-flash"), {
      target: { value: "gemini-pro" },
    });
    expect(props.onModelChange).toHaveBeenCalledWith("gemini-pro");
  });

  it("shows the OAuth hint instead of the API key for Google official", () => {
    renderFields({ partnerPromotionKey: "google-official" });
    expect(
      screen.getByText("provider.form.gemini.oauthTitle"),
    ).toBeInTheDocument();
    expect(screen.queryByDisplayValue("AIza-key")).not.toBeInTheDocument();
  });

  it("hides optional sections when disabled", () => {
    renderFields({ shouldShowSpeedTest: false, shouldShowModelField: false });
    expect(
      screen.queryByDisplayValue("https://gemini.example"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByPlaceholderText("gemini-3.5-flash"),
    ).not.toBeInTheDocument();
  });

  it("fetches models with the current endpoint and key", async () => {
    modelFetch.fetchModelsForConfig.mockResolvedValue([
      { id: "gemini-2.5-pro", ownedBy: "google" },
    ]);
    renderFields();

    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.fetchModels/ }),
    );

    await waitFor(() =>
      expect(modelFetch.fetchModelsForConfig).toHaveBeenCalledWith(
        "https://gemini.example",
        "AIza-key",
      ),
    );
    await waitFor(() =>
      expect(toastSuccess).toHaveBeenCalledWith(
        "providerForm.fetchModelsSuccess",
      ),
    );
    expect(
      screen.getByRole("button", { name: "common.moreOptions" }),
    ).toBeInTheDocument();
  });

  it("informs when no models come back and reports missing credentials", async () => {
    modelFetch.fetchModelsForConfig.mockResolvedValue([]);
    renderFields();
    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.fetchModels/ }),
    );
    await waitFor(() =>
      expect(toastInfo).toHaveBeenCalledWith("providerForm.fetchModelsEmpty"),
    );

    renderFields({ apiKey: "" });
    fireEvent.click(
      screen.getAllByRole("button", { name: /providerForm.fetchModels/ })[1],
    );
    expect(modelFetch.showFetchModelsError).toHaveBeenCalledWith(
      null,
      expect.any(Function),
      { hasApiKey: false, hasBaseUrl: true },
    );
  });

  it("opens and closes the endpoint speed test", () => {
    const props = renderFields();
    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.manageAndTest/ }),
    );
    expect(props.onEndpointModalToggle).toHaveBeenCalledWith(true);
  });

  it("renders the speed test for gemini when the modal is open", () => {
    const props = renderFields({ isEndpointModalOpen: true });
    expect(screen.getByTestId("speed-test")).toHaveAttribute(
      "data-app",
      "gemini",
    );
    fireEvent.click(screen.getByText("close-speed-test"));
    expect(props.onEndpointModalToggle).toHaveBeenCalledWith(false);
  });
});
