import type { PropsWithChildren } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { useForm } from "react-hook-form";
import { describe, expect, it, vi } from "vitest";
import { Form } from "@/components/ui/form";
import { OpenCodeModelDetails } from "@/components/providers/forms/opencode/OpenCodeModelDetails";
import type { OpenCodeModel } from "@/types";

/** CCS-1211: the model details panel split out of OpenCodeFormFields. */
const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function renderDetails(model: OpenCodeModel) {
  const onModelChange = vi.fn();
  const onLimitChange = vi.fn();
  render(
    <FormShell>
      <OpenCodeModelDetails
        modelKey="m"
        model={model}
        onModelChange={onModelChange}
        onLimitChange={onLimitChange}
      />
    </FormShell>,
  );
  return { onModelChange, onLimitChange };
}

describe("OpenCodeModelDetails", () => {
  it("shows empty states for extra fields and SDK options", () => {
    renderDetails({ name: "M" });
    expect(screen.getByText("opencode.noModelExtraFields")).toBeInTheDocument();
    expect(screen.getByText("opencode.noModelOptions")).toBeInTheDocument();
  });

  it("edits SDK option values as loose JSON", () => {
    const { onModelChange } = renderDetails({
      name: "M",
      options: { reasoning: { effort: "low" } },
    });
    const value = screen.getByDisplayValue('{"effort":"low"}');
    fireEvent.change(value, { target: { value: '{"effort":"high"}' } });
    expect(onModelChange).toHaveBeenCalledWith({
      name: "M",
      options: { reasoning: { effort: "high" } },
    });
  });

  it("renames an extra field and rejects reserved names", () => {
    const { onModelChange } = renderDetails({ name: "M", cost: 1 } as never);
    const key = screen.getByDisplayValue("cost");
    fireEvent.change(key, { target: { value: "name" } });
    fireEvent.blur(key);
    expect(onModelChange).not.toHaveBeenCalled();
    fireEvent.change(key, { target: { value: "price" } });
    fireEvent.blur(key);
    expect(onModelChange).toHaveBeenCalledWith({ name: "M", price: 1 });
  });

  it("removes an SDK option and reports limit edits", () => {
    const { onModelChange, onLimitChange } = renderDetails({
      name: "M",
      options: { a: "1" },
    });
    const deletes = screen.getAllByRole("button", { name: "common.delete" });
    fireEvent.click(deletes[deletes.length - 1]);
    expect(onModelChange).toHaveBeenCalledWith({
      name: "M",
      options: undefined,
    });
    fireEvent.change(document.getElementById("opencode-m-limit-output")!, {
      target: { value: "42" },
    });
    expect(onLimitChange).toHaveBeenCalledWith("output", "42");
  });
});
