import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { PricingEditModal } from "@/components/usage/PricingEditModal";
import type { ModelPricing } from "@/types/usage";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: string | { defaultValue?: string }) =>
      typeof options === "string" ? options : (options?.defaultValue ?? key),
  }),
}));

const mutateAsyncMock = vi.hoisted(() => vi.fn());
const toastErrorMock = vi.hoisted(() => vi.fn());
const existingPricing = vi.hoisted(() => ({ current: [] as unknown[] }));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("@/lib/query/usage", () => ({
  useUpdateModelPricing: () => ({
    mutateAsync: mutateAsyncMock,
    isPending: false,
  }),
  useModelPricing: () => ({ data: existingPricing.current }),
}));

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    children,
    footer,
  }: {
    children: React.ReactNode;
    footer?: React.ReactNode;
  }) => (
    <div>
      {children}
      {footer}
    </div>
  ),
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

const submitForm = () =>
  fireEvent.submit(document.getElementById("pricing-form") as HTMLFormElement);

describe("PricingEditModal", () => {
  beforeEach(() => {
    mutateAsyncMock.mockReset();
    mutateAsyncMock.mockResolvedValue(undefined);
    toastErrorMock.mockReset();
    existingPricing.current = [model];
  });

  it("all price inputs accept any decimal precision (step=any)", () => {
    render(<PricingEditModal open model={model} onClose={() => {}} />);

    for (const { id } of PRICE_FIELDS) {
      const input = screen.getByLabelText(
        /每百万 tokens/ as unknown as string,
        {
          selector: `#${id}`,
        },
      ) as HTMLInputElement;
      expect(input).toHaveAttribute("step", "any");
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

  it("saves a row whose cache read price has 6 decimals (CCS-173)", async () => {
    const seeded: ModelPricing = {
      ...model,
      modelId: "deepseek-v4-pro",
      cacheReadCostPerMillion: "0.003625",
    };
    render(<PricingEditModal open model={seeded} onClose={() => {}} />);

    const cacheReadInput = document.getElementById(
      "cacheReadCost",
    ) as HTMLInputElement;
    expect(cacheReadInput.checkValidity()).toBe(true);
    expect(
      (
        document.getElementById("pricing-form") as HTMLFormElement
      ).checkValidity(),
    ).toBe(true);

    fireEvent.change(document.getElementById("displayName")!, {
      target: { value: "DeepSeek V4 Pro" },
    });
    submitForm();

    await waitFor(() => expect(mutateAsyncMock).toHaveBeenCalledTimes(1));
    expect(mutateAsyncMock.mock.calls[0][0]).toMatchObject({
      modelId: "deepseek-v4-pro",
      displayName: "DeepSeek V4 Pro",
      cacheReadCost: "0.003625",
    });
  });

  it.each(["-1", "", "abc"])(
    "still rejects the invalid price %j with usage.invalidPrice",
    async (value) => {
      render(<PricingEditModal open model={model} onClose={() => {}} />);
      fireEvent.change(document.getElementById("inputCost")!, {
        target: { value },
      });
      submitForm();

      await waitFor(() =>
        expect(toastErrorMock).toHaveBeenCalledWith("价格必须为非负数"),
      );
      expect(mutateAsyncMock).not.toHaveBeenCalled();
    },
  );

  it("blocks adding a model whose ID already exists (CCS-173)", async () => {
    render(
      <PricingEditModal
        open
        isNew
        model={{ ...model, modelId: "" }}
        onClose={() => {}}
      />,
    );
    fireEvent.change(document.getElementById("modelId")!, {
      target: { value: "Vendor/DeepSeek-V4" },
    });
    submitForm();

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        expect.stringContaining("already exists"),
      ),
    );
    expect(mutateAsyncMock).not.toHaveBeenCalled();
  });

  it("adds a model whose ID is new", async () => {
    render(
      <PricingEditModal
        open
        isNew
        model={{ ...model, modelId: "" }}
        onClose={() => {}}
      />,
    );
    fireEvent.change(document.getElementById("modelId")!, {
      target: { value: "brand-new-model" },
    });
    submitForm();

    await waitFor(() => expect(mutateAsyncMock).toHaveBeenCalledTimes(1));
    expect(mutateAsyncMock.mock.calls[0][0].modelId).toBe("brand-new-model");
  });
});
