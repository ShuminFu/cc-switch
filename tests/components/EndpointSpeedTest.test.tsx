import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const vscodeApi = vi.hoisted(() => ({
  getCustomEndpoints: vi.fn(),
  testApiEndpoints: vi.fn(),
  addCustomEndpoint: vi.fn(),
  removeCustomEndpoint: vi.fn(),
}));
vi.mock("@/lib/api/vscode", () => ({ vscodeApi }));

import EndpointSpeedTest from "@/components/providers/forms/EndpointSpeedTest";

function setup(
  props: Partial<React.ComponentProps<typeof EndpointSpeedTest>> = {},
) {
  const onChange = vi.fn();
  const onCustomEndpointsChange = vi.fn();
  render(
    <EndpointSpeedTest
      appId="claude"
      value="https://a.example/"
      onChange={onChange}
      initialEndpoints={[
        { url: "https://a.example" },
        { url: "https://b.example/" },
      ]}
      onClose={() => {}}
      autoSelect
      onAutoSelectChange={() => {}}
      onCustomEndpointsChange={onCustomEndpointsChange}
      {...props}
    />,
  );
  return { onChange, onCustomEndpointsChange };
}

describe("EndpointSpeedTest (QA-07)", () => {
  beforeEach(() => {
    Object.values(vscodeApi).forEach((f) => f.mockReset());
    vscodeApi.getCustomEndpoints.mockResolvedValue([]);
  });

  it("lists de-duplicated, normalized candidates", () => {
    setup();
    expect(screen.getByText("https://a.example")).toBeInTheDocument();
    expect(screen.getByText("https://b.example")).toBeInTheDocument();
    expect(screen.getByText(/^2/)).toBeInTheDocument();
  });

  it("speed test auto-selects the fastest endpoint with the app timeout", async () => {
    vscodeApi.testApiEndpoints.mockResolvedValue([
      { url: "https://a.example", latency: 300, status: 200 },
      { url: "https://b.example", latency: 120.4, status: 200 },
    ]);
    const { onChange } = setup();
    fireEvent.click(screen.getByText("endpointTest.testSpeed"));
    await waitFor(() =>
      expect(onChange).toHaveBeenCalledWith("https://b.example"),
    );
    expect(vscodeApi.testApiEndpoints).toHaveBeenCalledWith(
      ["https://a.example", "https://b.example"],
      { timeoutSecs: 8 },
    );
    expect(await screen.findByText(/120/)).toBeInTheDocument();
  });

  it("shows the error when the speed test fails", async () => {
    vscodeApi.testApiEndpoints.mockRejectedValue(new Error("network down"));
    setup();
    fireEvent.click(screen.getByText("endpointTest.testSpeed"));
    expect(await screen.findByText("network down")).toBeInTheDocument();
  });

  it("validates new endpoints (http/https only, no duplicates)", async () => {
    const { onCustomEndpointsChange } = setup();
    const input = screen.getByPlaceholderText(
      "endpointTest.addEndpointPlaceholder",
    );
    const add = screen.getByRole("button", { name: "a11y.addEndpoint" });

    fireEvent.change(input, { target: { value: "ftp://files.example" } });
    fireEvent.click(add);
    expect(
      await screen.findByText("endpointTest.onlyHttps"),
    ).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "https://a.example/" } });
    fireEvent.click(add);
    expect(
      await screen.findByText("endpointTest.urlExists"),
    ).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "https://c.example/" } });
    fireEvent.click(add);
    expect(await screen.findByText("https://c.example")).toBeInTheDocument();
    await waitFor(() =>
      expect(onCustomEndpointsChange).toHaveBeenLastCalledWith(
        expect.arrayContaining(["https://c.example"]),
      ),
    );
  });

  it("edit mode loads saved custom endpoints and saves the diff", async () => {
    vscodeApi.getCustomEndpoints.mockResolvedValue([
      { url: "https://saved.example", addedAt: 0 },
    ]);
    vscodeApi.addCustomEndpoint.mockResolvedValue(undefined);
    vscodeApi.removeCustomEndpoint.mockResolvedValue(undefined);
    setup({ providerId: "p1", onCustomEndpointsChange: undefined });

    expect(
      await screen.findByText("https://saved.example"),
    ).toBeInTheDocument();
    fireEvent.change(
      screen.getByPlaceholderText("endpointTest.addEndpointPlaceholder"),
      { target: { value: "https://new.example" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "a11y.addEndpoint" }));
    await screen.findByText("https://new.example");
    fireEvent.click(screen.getByText("common.save"));
    await waitFor(() =>
      expect(vscodeApi.addCustomEndpoint).toHaveBeenCalledWith(
        "claude",
        "p1",
        "https://new.example",
      ),
    );
  });
});
