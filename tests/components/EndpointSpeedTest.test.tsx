import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import EndpointSpeedTest from "@/components/providers/forms/EndpointSpeedTest";

const vscodeApi = vi.hoisted(() => ({
  testApiEndpoints: vi.fn(),
  getCustomEndpoints: vi.fn(),
  addCustomEndpoint: vi.fn(),
  removeCustomEndpoint: vi.fn(),
}));

vi.mock("@/lib/api/vscode", () => ({ vscodeApi }));
// `t` must be referentially stable: the edit-mode loader effect depends on it.
const stableT = vi.hoisted(() => (key: string) => key);
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: stableT }),
}));

// framer-motion (FullScreenPanel) calls window.scrollTo.
window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;

type Props = ComponentProps<typeof EndpointSpeedTest>;

function renderPanel(overrides: Partial<Props> = {}) {
  const props: Props = {
    appId: "claude",
    value: "https://a.example/",
    onChange: vi.fn(),
    initialEndpoints: [
      { url: "https://a.example" },
      { url: "https://b.example/" },
    ],
    onClose: vi.fn(),
    autoSelect: false,
    onAutoSelectChange: vi.fn(),
    onCustomEndpointsChange: vi.fn(),
    ...overrides,
  };
  render(<EndpointSpeedTest {...props} />);
  return props;
}

const entryRow = (url: string) =>
  screen.getByText(url).closest("[role='button']") as HTMLElement;

describe("EndpointSpeedTest", () => {
  beforeEach(() => {
    Object.values(vscodeApi).forEach((fn) => fn.mockReset());
    vscodeApi.getCustomEndpoints.mockResolvedValue([]);
    vscodeApi.addCustomEndpoint.mockResolvedValue(undefined);
    vscodeApi.removeCustomEndpoint.mockResolvedValue(undefined);
  });

  it("lists normalized, de-duplicated endpoints and selects one", async () => {
    const user = userEvent.setup();
    const props = renderPanel();
    expect(screen.getByText("https://a.example")).toBeInTheDocument();
    expect(screen.getByText("https://b.example")).toBeInTheDocument();
    expect(screen.getByText(/^2/)).toHaveTextContent(
      "2 endpointTest.endpoints",
    );

    await user.click(entryRow("https://b.example"));
    expect(props.onChange).toHaveBeenCalledWith("https://b.example");
  });

  it("validates and adds custom endpoints", async () => {
    const user = userEvent.setup();
    const props = renderPanel();
    const input = screen.getByPlaceholderText(
      "endpointTest.addEndpointPlaceholder",
    );
    const add = screen.getByRole("button", { name: "common.add" });

    await user.click(add);
    expect(screen.getByText("endpointTest.enterValidUrl")).toBeInTheDocument();

    await user.type(input, "not a url");
    await user.click(add);
    expect(
      screen.getByText("endpointTest.invalidUrlFormat"),
    ).toBeInTheDocument();

    await user.clear(input);
    await user.type(input, "ftp://files.example");
    await user.click(add);
    expect(screen.getByText("endpointTest.onlyHttps")).toBeInTheDocument();

    await user.clear(input);
    await user.type(input, "https://a.example/");
    await user.click(add);
    expect(screen.getByText("endpointTest.urlExists")).toBeInTheDocument();

    await user.clear(input);
    await user.type(input, "https://c.example/{Enter}");
    expect(screen.getByText("https://c.example")).toBeInTheDocument();
    expect(input).toHaveValue("");
    expect(props.onCustomEndpointsChange).toHaveBeenLastCalledWith([
      "https://c.example",
    ]);
  });

  it("runs the speed test, shows latencies and auto-selects the fastest", async () => {
    vscodeApi.testApiEndpoints.mockResolvedValue([
      { url: "https://a.example", latency: 420.4, status: 200 },
      { url: "https://b.example", latency: 120.6, status: 200 },
    ]);
    const user = userEvent.setup();
    const props = renderPanel({ autoSelect: true });

    await user.click(
      screen.getByRole("button", { name: /endpointTest.testSpeed/ }),
    );

    expect(await screen.findByText("121ms")).toBeInTheDocument();
    expect(screen.getByText("420ms")).toBeInTheDocument();
    expect(vscodeApi.testApiEndpoints).toHaveBeenCalledWith(
      ["https://a.example", "https://b.example"],
      { timeoutSecs: 8 },
    );
    expect(props.onChange).toHaveBeenCalledWith("https://b.example");
  });

  it("marks endpoints without a result as failed and shows test errors", async () => {
    vscodeApi.testApiEndpoints.mockResolvedValueOnce([
      { url: "https://a.example", latency: null, error: "timeout" },
    ]);
    const user = userEvent.setup();
    renderPanel();
    const test = screen.getByRole("button", { name: /endpointTest.testSpeed/ });

    await user.click(test);
    await waitFor(() =>
      expect(screen.getAllByText("endpointTest.failed")).toHaveLength(2),
    );

    vscodeApi.testApiEndpoints.mockRejectedValueOnce(new Error("offline"));
    await user.click(test);
    expect(await screen.findByText("offline")).toBeInTheDocument();
  });

  it("removes the selected endpoint and falls back to the next one", () => {
    const props = renderPanel();
    const removeButton = entryRow("https://a.example").querySelector(
      "button",
    ) as HTMLButtonElement;
    fireEvent.click(removeButton);
    expect(screen.queryByText("https://a.example")).not.toBeInTheDocument();
    expect(props.onChange).toHaveBeenCalledWith("https://b.example");
  });

  it("forwards the auto-select checkbox", async () => {
    const user = userEvent.setup();
    const props = renderPanel();
    await user.click(screen.getByRole("checkbox"));
    expect(props.onAutoSelectChange).toHaveBeenCalledWith(true);
  });

  it("persists custom endpoint changes on save in edit mode", async () => {
    vscodeApi.getCustomEndpoints.mockResolvedValue([
      { url: "https://saved.example", addedAt: 0 },
    ]);
    const user = userEvent.setup();
    const props = renderPanel({ providerId: "p1", appId: "codex" });

    expect(
      await screen.findByText("https://saved.example"),
    ).toBeInTheDocument();
    expect(vscodeApi.getCustomEndpoints).toHaveBeenCalledWith("codex", "p1");

    fireEvent.click(
      entryRow("https://saved.example").querySelector(
        "button",
      ) as HTMLButtonElement,
    );
    await user.type(
      screen.getByPlaceholderText("endpointTest.addEndpointPlaceholder"),
      "https://new.example{Enter}",
    );
    await user.click(screen.getByRole("button", { name: /common.save/ }));

    await waitFor(() => expect(props.onClose).toHaveBeenCalled());
    expect(vscodeApi.addCustomEndpoint).toHaveBeenCalledWith(
      "codex",
      "p1",
      "https://new.example",
    );
    expect(vscodeApi.removeCustomEndpoint).toHaveBeenCalledWith(
      "codex",
      "p1",
      "https://saved.example",
    );
    expect(props.onCustomEndpointsChange).not.toHaveBeenCalled();
  });

  it("renders nothing when hidden", () => {
    renderPanel({ visible: false });
    expect(screen.queryByText("endpointTest.title")).not.toBeInTheDocument();
  });
});
