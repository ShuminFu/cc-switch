import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import AgentsDefaultsPanel from "@/components/openclaw/AgentsDefaultsPanel";
import type { OpenClawAgentsDefaults } from "@/types";

const mutateAsyncMock = vi.fn();
const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
let agentsData: OpenClawAgentsDefaults | null = null;

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("@/hooks/useOpenClaw", () => ({
  useOpenClawAgentsDefaults: () => ({ data: agentsData, isLoading: false }),
  useSaveOpenClawAgentsDefaults: () => ({
    mutateAsync: mutateAsyncMock,
    isPending: false,
  }),
}));

vi.mock("@/components/openclaw/hooks/useOpenClawModelOptions", () => ({
  useOpenClawModelOptions: () => ({
    options: [
      { value: "p/m", label: "P / M" },
      { value: "p/n", label: "P / N" },
    ],
    isLoading: false,
  }),
}));

// Render Radix Select as a native <select> so tests can pick values.
vi.mock("@/components/ui/select", () => {
  return {
    Select: ({
      value,
      onValueChange,
      children,
    }: {
      value: string;
      onValueChange: (v: string) => void;
      children: ReactNode;
    }) => (
      <select
        data-testid="model-select"
        value={value}
        onChange={(e) => onValueChange(e.target.value)}
      >
        {children}
      </select>
    ),
    SelectTrigger: () => null,
    SelectValue: () => null,
    SelectContent: ({ children }: { children: ReactNode }) => <>{children}</>,
    SelectItem: ({
      value,
      children,
    }: {
      value: string;
      children: ReactNode;
    }) => <option value={value}>{children}</option>,
  };
});

const clickSave = () => {
  fireEvent.click(screen.getByRole("button", { name: /common\.save/ }));
};

describe("AgentsDefaultsPanel save payload", () => {
  beforeEach(() => {
    mutateAsyncMock.mockReset();
    mutateAsyncMock.mockResolvedValue(undefined);
    agentsData = null;
  });

  it("drops the model key when 'Not set' is chosen without fallbacks", async () => {
    agentsData = {
      model: { primary: "p/m" },
      models: { "p/m": { alias: "main" } },
      customField: "keep-me",
    } as OpenClawAgentsDefaults;

    render(<AgentsDefaultsPanel />);

    const [primary] = screen.getAllByTestId("model-select");
    expect(primary).toHaveValue("p/m");
    fireEvent.change(primary, { target: { value: "__unset__" } });
    clickSave();

    await waitFor(() => expect(mutateAsyncMock).toHaveBeenCalledTimes(1));
    const payload = mutateAsyncMock.mock.calls[0][0];
    expect(payload).not.toHaveProperty("model");
    // Unknown fields are preserved
    expect(payload.models).toEqual({ "p/m": { alias: "main" } });
    expect(payload.customField).toBe("keep-me");
  });

  it("blocks saving fallbacks without a primary model", async () => {
    agentsData = {
      model: { primary: "p/m", fallbacks: ["p/n"] },
    } as OpenClawAgentsDefaults;

    render(<AgentsDefaultsPanel />);

    const [primary] = screen.getAllByTestId("model-select");
    fireEvent.change(primary, { target: { value: "__unset__" } });
    clickSave();

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(String(toastErrorMock.mock.calls[0][0])).toContain("primary model");
    expect(mutateAsyncMock).not.toHaveBeenCalled();
  });

  it("saves primary and fallbacks together", async () => {
    agentsData = {
      model: { primary: "p/m", fallbacks: ["p/n"] },
    } as OpenClawAgentsDefaults;

    render(<AgentsDefaultsPanel />);
    clickSave();

    await waitFor(() => expect(mutateAsyncMock).toHaveBeenCalledTimes(1));
    expect(mutateAsyncMock.mock.calls[0][0].model).toEqual({
      primary: "p/m",
      fallbacks: ["p/n"],
    });
    expect(toastSuccessMock).toHaveBeenCalled();
  });
});
