import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps, PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { HermesFormFields } from "@/components/providers/forms/HermesFormFields";
import { Form } from "@/components/ui/form";

const modelFetch = vi.hoisted(() => ({
  fetchModelsForConfig: vi.fn(),
  showFetchModelsError: vi.fn(),
}));
const toastInfo = vi.fn();

vi.mock("@/lib/api/model-fetch", () => modelFetch);
vi.mock("@/components/ui/select", () => import("../utils/nativeSelectMock"));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    info: (...args: unknown[]) => toastInfo(...args),
    error: vi.fn(),
  },
}));

type Props = ComponentProps<typeof HermesFormFields>;

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function renderFields(overrides: Partial<Props> = {}) {
  const props: Props = {
    baseUrl: "https://hermes.example/v1",
    onBaseUrlChange: vi.fn(),
    apiKey: "sk-hermes",
    onApiKeyChange: vi.fn(),
    category: "third_party",
    shouldShowApiKeyLink: false,
    websiteUrl: "",
    apiMode: "chat_completions",
    onApiModeChange: vi.fn(),
    models: [{ id: "hermes-4", name: "Hermes 4" }],
    onModelsChange: vi.fn(),
    rateLimitDelay: undefined,
    onRateLimitDelayChange: vi.fn(),
    ...overrides,
  };
  render(
    <FormShell>
      <HermesFormFields {...props} />
    </FormShell>,
  );
  return props;
}

describe("HermesFormFields", () => {
  beforeEach(() => {
    modelFetch.fetchModelsForConfig.mockReset();
    modelFetch.showFetchModelsError.mockReset();
  });

  it("switches the API mode", async () => {
    const user = userEvent.setup();
    const props = renderFields();
    await user.selectOptions(
      screen.getByDisplayValue("hermes.form.apiModeChatCompletions"),
      "anthropic_messages",
    );
    expect(props.onApiModeChange).toHaveBeenCalledWith("anthropic_messages");
  });

  it.each([
    ["", "hermes.form.baseUrlRequired"],
    ["not a url", "hermes.form.baseUrlInvalid"],
    ["ftp://files.example", "hermes.form.baseUrlScheme"],
  ])(
    "validates base URL %j only after the field is touched",
    (baseUrl, error) => {
      renderFields({ baseUrl });
      const input = screen.getByLabelText("hermes.form.baseUrl");
      expect(screen.queryByText(error)).not.toBeInTheDocument();

      fireEvent.blur(input);
      expect(screen.getByText(error)).toBeInTheDocument();
      expect(input).toHaveAttribute("aria-invalid", "true");
    },
  );

  it("accepts template tokens in the base URL", () => {
    renderFields({ baseUrl: "https://${HOST}/v1" });
    fireEvent.blur(screen.getByLabelText("hermes.form.baseUrl"));
    expect(screen.getByText("hermes.form.baseUrlHint")).toBeInTheDocument();
  });

  it("adds, edits and removes models", async () => {
    const user = userEvent.setup();
    const props = renderFields();

    await user.click(
      screen.getByRole("button", { name: /hermes.form.addModel/ }),
    );
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      { id: "hermes-4", name: "Hermes 4" },
      { id: "", name: "", context_length: undefined },
    ]);

    fireEvent.change(screen.getByDisplayValue("Hermes 4"), {
      target: { value: "Hermes Four" },
    });
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      { id: "hermes-4", name: "Hermes Four" },
    ]);

    await user.click(
      screen.getByRole("button", { name: /hermes.form.advancedOptions/ }),
    );
    fireEvent.change(screen.getByPlaceholderText("200000"), {
      target: { value: "131072" },
    });
    expect(props.onModelsChange).toHaveBeenLastCalledWith([
      { id: "hermes-4", name: "Hermes 4", context_length: 131072 },
    ]);

    await user.click(screen.getByRole("button", { name: "common.delete" }));
    expect(props.onModelsChange).toHaveBeenLastCalledWith([]);
  });

  it("parses the rate limit delay and auto-expands when set", () => {
    const props = renderFields({ rateLimitDelay: 0.5 });
    const delay = screen.getByPlaceholderText("0.5");
    expect(delay).toHaveValue(0.5);

    fireEvent.change(delay, { target: { value: "1.5" } });
    expect(props.onRateLimitDelayChange).toHaveBeenLastCalledWith(1.5);
    fireEvent.change(delay, { target: { value: "" } });
    expect(props.onRateLimitDelayChange).toHaveBeenLastCalledWith(undefined);
  });

  it("informs when the endpoint returns no models", async () => {
    modelFetch.fetchModelsForConfig.mockResolvedValue([]);
    renderFields();
    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.fetchModels/ }),
    );
    await waitFor(() =>
      expect(toastInfo).toHaveBeenCalledWith("providerForm.fetchModelsEmpty"),
    );
    expect(modelFetch.fetchModelsForConfig).toHaveBeenCalledWith(
      "https://hermes.example/v1",
      "sk-hermes",
    );
  });
});
