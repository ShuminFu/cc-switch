import { render, screen, fireEvent, act } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { PricingEditModal } from "@/components/usage/PricingEditModal";
import type { ModelPricing } from "@/types/usage";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: string | { defaultValue?: string }) =>
      typeof options === "string" ? options : (options?.defaultValue ?? key),
  }),
}));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

const mutateAsyncMock = vi.hoisted(() => vi.fn());

vi.mock("@/lib/query/usage", () => ({
  useUpdateModelPricing: () => ({
    mutateAsync: mutateAsyncMock,
    isPending: false,
  }),
}));

interface RecordedPanelProps {
  isDirty?: boolean;
  onSave?: () => void | Promise<unknown>;
  saveDisabled?: boolean;
}

// 记录面板最近一次收到的 props（未保存守卫与 Mod+S 由真实面板实现，这里只断言接线）
const panelProps = vi.hoisted(() => ({
  current: null as RecordedPanelProps | null,
}));

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    children,
    footer,
    ...rest
  }: {
    children: React.ReactNode;
    footer?: React.ReactNode;
  } & RecordedPanelProps) => {
    panelProps.current = rest;
    return (
      <div>
        {children}
        {footer}
      </div>
    );
  },
}));

const model: ModelPricing = {
  modelId: "deepseek-v4",
  displayName: "DeepSeek V4",
  inputCostPerMillion: "1",
  outputCostPerMillion: "3",
  cacheReadCostPerMillion: "0.0028",
  cacheCreationCostPerMillion: "0",
};

const PRICE_FIELDS = [
  { id: "inputCost", label: "输入成本" },
  { id: "outputCost", label: "输出成本" },
  { id: "cacheReadCost", label: "缓存读取成本" },
  { id: "cacheCreationCost", label: "缓存写入成本" },
] as const;

describe("PricingEditModal", () => {
  beforeEach(() => {
    mutateAsyncMock.mockReset();
    mutateAsyncMock.mockResolvedValue(undefined);
    panelProps.current = null;
  });

  it("reports dirty after editing a price and onSave submits", async () => {
    const onClose = vi.fn();
    render(<PricingEditModal open model={model} onClose={onClose} />);

    expect(panelProps.current?.isDirty).toBe(false);
    expect(panelProps.current?.saveDisabled).toBe(false);

    const inputCost = document.getElementById("inputCost") as HTMLInputElement;
    fireEvent.change(inputCost, { target: { value: "2.5" } });
    expect(panelProps.current?.isDirty).toBe(true);

    // 改回原值后不再视为未保存
    fireEvent.change(inputCost, { target: { value: "1" } });
    expect(panelProps.current?.isDirty).toBe(false);

    fireEvent.change(inputCost, { target: { value: "2.5" } });
    await act(async () => {
      await panelProps.current?.onSave?.();
    });

    expect(mutateAsyncMock).toHaveBeenCalledTimes(1);
    expect(mutateAsyncMock).toHaveBeenCalledWith(
      expect.objectContaining({ modelId: "deepseek-v4", inputCost: "2.5" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("onSave goes through native form validation like the submit button", async () => {
    render(<PricingEditModal open model={model} onClose={() => {}} />);

    fireEvent.change(document.getElementById("displayName")!, {
      target: { value: "" },
    });
    await act(async () => {
      await panelProps.current?.onSave?.();
    });

    expect(mutateAsyncMock).not.toHaveBeenCalled();
  });

  it("all price inputs have step=0.0001", () => {
    render(<PricingEditModal open model={model} onClose={() => {}} />);

    for (const { id } of PRICE_FIELDS) {
      const input = screen.getByLabelText(
        /每百万 tokens/ as unknown as string,
        {
          selector: `#${id}`,
        },
      ) as HTMLInputElement;
      expect(input).toHaveAttribute("step", "0.0001");
    }
  });

  it("accepts precise cache read cost like 0.0028", () => {
    render(<PricingEditModal open model={model} onClose={() => {}} />);

    const cacheReadInput = document.getElementById(
      "cacheReadCost",
    ) as HTMLInputElement;
    expect(cacheReadInput.value).toBe("0.0028");
    expect(cacheReadInput.checkValidity()).toBe(true);
  });

  it("allows user to input sub-cent prices via change event", () => {
    render(<PricingEditModal open model={model} onClose={() => {}} isNew />);

    const cacheReadInput = document.getElementById(
      "cacheReadCost",
    ) as HTMLInputElement;

    fireEvent.change(cacheReadInput, { target: { value: "0.0015" } });
    expect(cacheReadInput.value).toBe("0.0015");
  });
});
