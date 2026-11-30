import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue ?? key,
  }),
}));

import { ProviderFilterSelect } from "@/components/sessions/ProviderFilterSelect";

describe("ProviderFilterSelect (REF-22)", () => {
  // jsdom 没有 scrollIntoView；Radix Select 打开时会调用
  Element.prototype.scrollIntoView = vi.fn();

  it("lists the same apps as before and reports the selection", async () => {
    const onChange = vi.fn();
    render(
      <TooltipProvider>
        <ProviderFilterSelect value="all" onChange={onChange} />
      </TooltipProvider>,
    );
    await userEvent.click(screen.getByRole("combobox", { name: /供应商筛选/ }));
    // 每项文本 = 图标 fallback + 标签；只取最后一个 span（标签）
    const options = screen
      .getAllByRole("option")
      .map((o) => Array.from(o.querySelectorAll("span")).at(-1)?.textContent);
    expect(options).toEqual([
      "sessionManager.providerFilterAll",
      "Codex",
      "Grok Build",
      "Claude Code",
      "OpenCode",
      "OpenClaw",
      "Gemini CLI",
    ]);
    const openclaw = screen
      .getAllByRole("option")
      .find(
        (o) =>
          Array.from(o.querySelectorAll("span")).at(-1)?.textContent ===
          "OpenClaw",
      )!;
    await userEvent.click(openclaw);
    expect(onChange).toHaveBeenCalledWith("openclaw");
  });
});
