import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import type { ProviderFormValues } from "@/components/providers/forms/ProviderForm";

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogContent: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogHeader: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogTitle: ({ children }: { children: React.ReactNode }) => (
    <h1>{children}</h1>
  ),
  DialogDescription: ({ children }: { children: React.ReactNode }) => (
    <p>{children}</p>
  ),
  DialogFooter: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
}));

// Props the Add dialog last passed to its (real) FullScreenPanel.
const panelProps = vi.hoisted(() => ({
  current: null as null | {
    isDirty?: boolean;
    onSave?: () => void;
    saveDisabled?: boolean;
  },
}));

vi.mock("@/components/common/FullScreenPanel", async (importOriginal) => {
  const actual =
    await importOriginal<
      typeof import("@/components/common/FullScreenPanel")
    >();
  return {
    FullScreenPanel: (
      props: React.ComponentProps<typeof actual.FullScreenPanel>,
    ) => {
      // Ignore nested panels (e.g. the universal-provider modal)
      if (props.title === "provider.addNewProvider") {
        panelProps.current = props;
      }
      return <actual.FullScreenPanel {...props} />;
    },
  };
});

let mockFormValues: ProviderFormValues;

vi.mock("@/components/providers/forms/ProviderForm", () => ({
  ProviderForm: ({
    onSubmit,
    onDirtyChange,
  }: {
    onSubmit: (values: ProviderFormValues) => void;
    onDirtyChange?: (dirty: boolean) => void;
  }) => (
    <form
      id="provider-form"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit(mockFormValues);
      }}
    >
      <button type="button" onClick={() => onDirtyChange?.(true)}>
        mark-dirty
      </button>
      <button type="button" onClick={() => onDirtyChange?.(false)}>
        mark-clean
      </button>
    </form>
  ),
}));

describe("AddProviderDialog", () => {
  beforeEach(() => {
    panelProps.current = null;
    mockFormValues = {
      name: "Test Provider",
      websiteUrl: "https://provider.example.com",
      settingsConfig: JSON.stringify({ env: {}, config: {} }),
      meta: {
        custom_endpoints: {
          "https://api.new-endpoint.com": {
            url: "https://api.new-endpoint.com",
            addedAt: 1,
          },
        },
      },
    };
  });

  it("使用 ProviderForm 返回的自定义端点", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);
    const handleOpenChange = vi.fn();

    render(
      <AddProviderDialog
        open
        onOpenChange={handleOpenChange}
        appId="claude"
        onSubmit={handleSubmit}
      />,
    );

    fireEvent.click(
      screen.getByRole("button", {
        name: "common.add",
      }),
    );

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));

    const submitted = handleSubmit.mock.calls[0][0];
    expect(submitted.meta?.custom_endpoints).toEqual(
      mockFormValues.meta?.custom_endpoints,
    );
    expect(handleOpenChange).toHaveBeenCalledWith(false);
  });

  it("在缺少自定义端点时回退到配置中的 baseUrl", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);

    mockFormValues = {
      name: "Base URL Provider",
      websiteUrl: "",
      settingsConfig: JSON.stringify({
        env: { ANTHROPIC_BASE_URL: "https://claude.base" },
        config: {},
      }),
    };

    render(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="claude"
        onSubmit={handleSubmit}
      />,
    );

    fireEvent.click(
      screen.getByRole("button", {
        name: "common.add",
      }),
    );

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));

    const submitted = handleSubmit.mock.calls[0][0];
    expect(submitted.meta?.custom_endpoints).toEqual({
      "https://claude.base": {
        url: "https://claude.base",
        addedAt: expect.any(Number),
        lastUsed: undefined,
      },
    });
  });

  it("新建 Grok Build 自定义供应商时不补默认 Grok 图标", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);

    mockFormValues = {
      name: "tes 1",
      websiteUrl: "",
      icon: "",
      iconColor: "",
      settingsConfig: JSON.stringify({
        config: `[models]
default = "grok-4.5"

[model."grok-4.5"]
model = "grok-4.5"
base_url = "https://grok.example.com/v1"
name = "tes 1"
api_key = "secret"
api_backend = "responses"
context_window = 500000
`,
      }),
    };

    render(
      <AddProviderDialog
        open
        onOpenChange={vi.fn()}
        appId="grokbuild"
        onSubmit={handleSubmit}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "common.add" }));

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));

    const submitted = handleSubmit.mock.calls[0][0];
    expect(submitted.icon).toBeUndefined();
    expect(submitted.iconColor).toBeUndefined();
  });
  it("passes isDirty from onDirtyChange to the panel", () => {
    const handleOpenChange = vi.fn();
    render(
      <AddProviderDialog
        open
        onOpenChange={handleOpenChange}
        appId="opencode"
        onSubmit={vi.fn()}
      />,
    );
    expect(panelProps.current?.isDirty).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "mark-dirty" }));
    expect(panelProps.current?.isDirty).toBe(true);

    // Back asks before discarding instead of closing
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(handleOpenChange).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "mark-clean" }));
    expect(panelProps.current?.isDirty).toBe(false);
  });

  it("onSave submits the provider form", async () => {
    const handleSubmit = vi.fn().mockResolvedValue(undefined);
    const handleOpenChange = vi.fn();
    render(
      <AddProviderDialog
        open
        onOpenChange={handleOpenChange}
        appId="claude"
        onSubmit={handleSubmit}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "mark-dirty" }));
    expect(panelProps.current?.saveDisabled).toBe(false);

    // Mod+S through the real panel's keyboard handler
    fireEvent.keyDown(window, { key: "s", ctrlKey: true });

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    expect(handleSubmit.mock.calls[0][0].name).toBe("Test Provider");
    // A successful save closes directly, without the discard prompt
    expect(handleOpenChange).toHaveBeenCalledWith(false);
  });
});
