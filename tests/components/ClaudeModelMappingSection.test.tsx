import type { PropsWithChildren } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { useForm } from "react-hook-form";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { Form } from "@/components/ui/form";

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMocks }));

import {
  ClaudeModelMappingSection,
  buildModelRoleRows,
  roleModelWrites,
  type ClaudeModelValues,
} from "@/components/providers/forms/claude/ClaudeModelMappingSection";
import { ClaudeModelInput } from "@/components/providers/forms/claude/ClaudeModelInput";
import type { ClaudeModelSource } from "@/components/providers/forms/claude/useClaudeModelFetch";

/** CCS-1211: the model-mapping section split out of ClaudeFormFields. */
const EMPTY: ClaudeModelValues = {
  claudeModel: "",
  defaultHaikuModel: "",
  defaultHaikuModelName: "",
  defaultSonnetModel: "",
  defaultSonnetModelName: "",
  defaultOpusModel: "",
  defaultOpusModelName: "",
  defaultFableModel: "",
  defaultFableModelName: "",
  subagentModel: "",
};

const GENERIC: ClaudeModelSource = {
  kind: "generic",
  models: [],
  loading: false,
};

const FormShell = ({ children }: PropsWithChildren) => {
  const form = useForm();
  return <Form {...form}>{children}</Form>;
};

function renderSection(
  values: Partial<ClaudeModelValues> = {},
  source: ClaudeModelSource = GENERIC,
) {
  const onModelChange = vi.fn();
  const onFetchModels = vi.fn();
  render(
    <FormShell>
      <ClaudeModelMappingSection
        values={{ ...EMPTY, ...values }}
        onModelChange={onModelChange}
        source={source}
        onFetchModels={onFetchModels}
      />
    </FormShell>,
  );
  return { onModelChange, onFetchModels };
}

describe("ClaudeModelMappingSection", () => {
  beforeEach(() => vi.clearAllMocks());

  it("syncs the display name while it still mirrors the model", () => {
    const [sonnet] = buildModelRoleRows({
      ...EMPTY,
      defaultSonnetModel: "old",
      defaultSonnetModelName: "old",
    });
    expect(roleModelWrites(sonnet, "new")).toEqual([
      ["ANTHROPIC_DEFAULT_SONNET_MODEL", "new"],
      ["ANTHROPIC_DEFAULT_SONNET_MODEL_NAME", "new"],
    ]);
    const [custom] = buildModelRoleRows({
      ...EMPTY,
      defaultSonnetModel: "old",
      defaultSonnetModelName: "My label",
    });
    expect(roleModelWrites(custom, "new")).toEqual([
      ["ANTHROPIC_DEFAULT_SONNET_MODEL", "new"],
    ]);
  });

  it("strips the 1M marker for roles without 1M support", () => {
    const haiku = buildModelRoleRows(EMPTY).find((r) => r.role === "haiku")!;
    expect(roleModelWrites(haiku, "fast-model[1m]")[0]).toEqual([
      "ANTHROPIC_DEFAULT_HAIKU_MODEL",
      "fast-model",
    ]);
  });

  it("disables quick set without any model and fetches on demand", () => {
    const { onFetchModels } = renderSection();
    expect(
      screen.getByRole("button", { name: /providerForm.quickSetModels/ }),
    ).toBeDisabled();
    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.fetchModels/ }),
    );
    expect(onFetchModels).toHaveBeenCalledTimes(1);
  });

  it("quick set copies the first model into every role", () => {
    const { onModelChange } = renderSection({ claudeModel: "base-model" });
    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.quickSetModels/ }),
    );
    expect(onModelChange).toHaveBeenCalledWith(
      "ANTHROPIC_DEFAULT_OPUS_MODEL",
      "base-model",
    );
    expect(onModelChange).toHaveBeenCalledWith(
      "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
      "base-model",
    );
    expect(onModelChange).toHaveBeenCalledWith(
      "CLAUDE_CODE_SUBAGENT_MODEL",
      "base-model",
    );
    expect(toastMocks.success).toHaveBeenCalledWith(
      "providerForm.quickSetSuccess",
    );
  });

  it("edits a role's request model and display name", () => {
    const { onModelChange } = renderSection();
    fireEvent.change(document.getElementById("claudeDefaultOpusModel")!, {
      target: { value: "big-model" },
    });
    expect(onModelChange).toHaveBeenCalledWith(
      "ANTHROPIC_DEFAULT_OPUS_MODEL",
      "big-model",
    );
    expect(onModelChange).toHaveBeenCalledWith(
      "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
      "big-model",
    );
  });

  it("toggles the fallback model's 1M flag only with a model set", () => {
    const { onModelChange } = renderSection({ claudeModel: "base-model" });
    const checkboxes = screen.getAllByRole("checkbox");
    // The fallback model's checkbox is the last one.
    fireEvent.click(checkboxes[checkboxes.length - 1]);
    expect(onModelChange).toHaveBeenCalledWith(
      "ANTHROPIC_MODEL",
      expect.stringContaining("base-model"),
    );
    expect(onModelChange.mock.calls.at(-1)![1]).not.toBe("base-model");
  });

  it("shows a spinner on the fetch button while loading", () => {
    renderSection({}, { ...GENERIC, loading: true });
    expect(
      screen.getByRole("button", { name: /providerForm.fetchModels/ }),
    ).toBeDisabled();
  });
});

describe("ClaudeModelInput", () => {
  it("shows a busy picker while Copilot models load", () => {
    render(
      <ClaudeModelInput
        id="m"
        value=""
        onChange={vi.fn()}
        source={{ kind: "copilot", models: [], loading: true }}
      />,
    );
    expect(
      screen.getByRole("button", { name: "common.loading" }),
    ).toBeDisabled();
  });

  it("is a plain input for Copilot before models are fetched", () => {
    const onChange = vi.fn();
    render(
      <ClaudeModelInput
        id="m"
        value=""
        onChange={onChange}
        source={{ kind: "copilot", models: [], loading: false }}
      />,
    );
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "x" } });
    expect(onChange).toHaveBeenCalledWith("x");
  });

  it("offers fetched Copilot models in a picker", () => {
    render(
      <ClaudeModelInput
        id="m"
        value=""
        onChange={vi.fn()}
        source={{
          kind: "copilot",
          models: [
            { id: "m-1", name: "M 1", vendor: "VendorB" },
            { id: "m-2", name: "M 2", vendor: "VendorA" },
          ] as never,
          loading: false,
        }}
      />,
    );
    expect(
      screen.getByRole("button", { name: "providerForm.chooseFetchedModel" }),
    ).toBeInTheDocument();
  });
});
