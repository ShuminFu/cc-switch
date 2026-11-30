/**
 * CCS-614: the model list editors of the OpenClaw and Hermes forms, pinned
 * before they move onto the shared ModelListEditor.
 */
import { useState, type PropsWithChildren } from "react";
import { useForm } from "react-hook-form";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { OpenClawFormFields } from "@/components/providers/forms/OpenClawFormFields";
import { HermesFormFields } from "@/components/providers/forms/HermesFormFields";
import type { HermesModel } from "@/config/hermesProviderPresets";
import { Form } from "@/components/ui/form";
import type { OpenClawModel } from "@/types";

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

const fetchModelsMock = vi.hoisted(() => vi.fn());
const showFetchErrorMock = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/model-fetch", () => ({
  fetchModelsForConfig: fetchModelsMock,
  showFetchModelsError: showFetchErrorMock,
}));

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  info: vi.fn(),
  error: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

let latestOpenClaw: OpenClawModel[] = [];
function OpenClawHarness({
  initial,
  baseUrl = "https://api.example.com/v1",
  apiKey = "sk-1",
}: {
  initial: OpenClawModel[];
  baseUrl?: string;
  apiKey?: string;
}) {
  const [models, setModels] = useState(initial);
  latestOpenClaw = models;
  return (
    <FormShell>
      <OpenClawFormFields
        baseUrl={baseUrl}
        onBaseUrlChange={() => {}}
        apiKey={apiKey}
        onApiKeyChange={() => {}}
        shouldShowApiKeyLink={false}
        websiteUrl=""
        api="openai-completions"
        onApiChange={() => {}}
        models={models}
        onModelsChange={setModels}
        userAgent={false}
        onUserAgentChange={() => {}}
      />
    </FormShell>
  );
}

let latestHermes: HermesModel[] = [];
function HermesHarness({ initial }: { initial: HermesModel[] }) {
  const [models, setModels] = useState(initial);
  latestHermes = models;
  return (
    <FormShell>
      <HermesFormFields
        baseUrl="https://api.example.com/v1"
        onBaseUrlChange={() => {}}
        apiKey="sk-1"
        onApiKeyChange={() => {}}
        shouldShowApiKeyLink={false}
        websiteUrl=""
        apiMode="chat_completions"
        onApiModeChange={() => {}}
        models={models}
        onModelsChange={setModels}
        rateLimitDelay={undefined}
        onRateLimitDelayChange={() => {}}
      />
    </FormShell>
  );
}

beforeEach(() => {
  fetchModelsMock.mockReset();
  showFetchErrorMock.mockReset();
  toastMock.success.mockReset();
  toastMock.info.mockReset();
});

describe("OpenClaw model list (CCS-614)", () => {
  it("shows the empty state and adds a text-input model", () => {
    render(<OpenClawHarness initial={[]} />);
    expect(screen.getByText("openclaw.noModels")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "openclaw.addModel" }));
    expect(latestOpenClaw).toEqual([
      {
        id: "",
        name: "",
        contextWindow: undefined,
        maxTokens: undefined,
        cost: undefined,
        input: ["text"],
      },
    ]);
    expect(screen.getByText("openclaw.primaryModel")).toBeInTheDocument();
  });

  it("edits, labels and removes models", () => {
    render(
      <OpenClawHarness
        initial={[
          { id: "a", name: "A" },
          { id: "b", name: "B" },
        ]}
      />,
    );
    expect(screen.getByText("openclaw.primaryModel")).toBeInTheDocument();
    expect(screen.getByText("openclaw.fallbackModel")).toBeInTheDocument();

    fireEvent.change(screen.getByDisplayValue("b"), {
      target: { value: "b2" },
    });
    fireEvent.change(screen.getByDisplayValue("B"), {
      target: { value: "Bee" },
    });
    expect(latestOpenClaw[1]).toEqual({ id: "b2", name: "Bee" });

    fireEvent.click(
      screen.getAllByRole("button", { name: "common.delete" })[0],
    );
    expect(latestOpenClaw).toEqual([{ id: "b2", name: "Bee" }]);
    expect(screen.getByDisplayValue("b2")).toBeInTheDocument();
  });

  it("edits the advanced options of a model", () => {
    render(<OpenClawHarness initial={[{ id: "a", name: "A" }]} />);
    fireEvent.click(
      screen.getByRole("button", { name: "openclaw.advancedOptions" }),
    );

    fireEvent.change(screen.getByPlaceholderText("200000"), {
      target: { value: "128000" },
    });
    fireEvent.change(screen.getByPlaceholderText("32000"), {
      target: { value: "8000" },
    });
    fireEvent.change(screen.getByPlaceholderText("3"), {
      target: { value: "1.5" },
    });
    fireEvent.change(screen.getByPlaceholderText("0.3"), {
      target: { value: "0.25" },
    });
    fireEvent.click(screen.getAllByRole("switch")[1]);
    fireEvent.click(screen.getByRole("checkbox", { name: "image" }));

    expect(latestOpenClaw[0]).toMatchObject({
      contextWindow: 128000,
      maxTokens: 8000,
      reasoning: true,
      input: ["text", "image"],
      cost: { input: 1.5, output: 0, cacheRead: 0.25 },
    });
  });

  it("fetches models and picks one from the dropdown", async () => {
    fetchModelsMock.mockResolvedValue([
      { id: "gpt-x", ownedBy: "openai" },
      { id: "claude-y", ownedBy: "anthropic" },
    ]);
    render(<OpenClawHarness initial={[{ id: "", name: "" }]} />);

    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "providerForm.fetchModelsSuccess",
      ),
    );
    expect(fetchModelsMock).toHaveBeenCalledWith(
      "https://api.example.com/v1",
      "sk-1",
    );

    await userEvent.click(
      screen.getByRole("button", { name: "providerForm.chooseFetchedModel" }),
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "gpt-x" }),
    );
    expect(latestOpenClaw[0].id).toBe("gpt-x");
  });

  it("reports missing credentials and empty results", async () => {
    const { unmount } = render(
      <OpenClawHarness initial={[]} baseUrl="" apiKey="sk-1" />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    expect(showFetchErrorMock).toHaveBeenCalledWith(null, expect.anything(), {
      hasApiKey: true,
      hasBaseUrl: false,
    });
    expect(fetchModelsMock).not.toHaveBeenCalled();
    unmount();

    fetchModelsMock.mockResolvedValue([]);
    render(<OpenClawHarness initial={[]} />);
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    await waitFor(() =>
      expect(toastMock.info).toHaveBeenCalledWith(
        "providerForm.fetchModelsEmpty",
      ),
    );
    expect(
      screen.queryByRole("button", {
        name: "providerForm.chooseFetchedModel",
      }),
    ).not.toBeInTheDocument();
  });

  it("reports fetch failures", async () => {
    const error = new Error("401");
    fetchModelsMock.mockRejectedValue(error);
    render(<OpenClawHarness initial={[]} />);
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    await waitFor(() =>
      expect(showFetchErrorMock).toHaveBeenCalledWith(error, expect.anything()),
    );
  });
});

describe("Hermes model list (CCS-614)", () => {
  it("adds, edits and removes models", () => {
    const { unmount } = render(<HermesHarness initial={[]} />);
    expect(screen.getByText("hermes.form.noModels")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "hermes.form.addModel" }),
    );
    expect(latestHermes).toEqual([{ id: "", name: "" }]);
    unmount();

    render(<HermesHarness initial={[{ id: "m0", name: "" }]} />);
    expect(screen.getByText("hermes.form.primaryModel")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "hermes.form.addModel" }),
    );
    expect(screen.getByText("hermes.form.fallbackModel")).toBeInTheDocument();
    fireEvent.change(screen.getByDisplayValue("m0"), {
      target: { value: "m1" },
    });
    expect(latestHermes[0].id).toBe("m1");

    fireEvent.click(
      screen.getAllByRole("button", { name: "common.delete" })[1],
    );
    expect(latestHermes).toEqual([{ id: "m1", name: "" }]);
  });

  it("edits the context length in the advanced options", () => {
    render(<HermesHarness initial={[{ id: "m1", name: "M1" }]} />);
    fireEvent.click(
      screen.getByRole("button", { name: "hermes.form.advancedOptions" }),
    );
    fireEvent.change(screen.getByPlaceholderText("200000"), {
      target: { value: "64000" },
    });
    expect(latestHermes[0]).toEqual({
      id: "m1",
      name: "M1",
      context_length: 64000,
    });
    fireEvent.change(screen.getByPlaceholderText("200000"), {
      target: { value: "" },
    });
    expect(latestHermes[0].context_length).toBeUndefined();
  });

  it("fetches models for the dropdown", async () => {
    fetchModelsMock.mockResolvedValue([{ id: "hermes-3" }]);
    render(<HermesHarness initial={[{ id: "", name: "" }]} />);
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    await userEvent.click(
      await screen.findByRole("button", {
        name: "providerForm.chooseFetchedModel",
      }),
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "hermes-3" }),
    );
    expect(latestHermes[0].id).toBe("hermes-3");
  });
});
