import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TooltipProvider } from "@/components/ui/tooltip";
import { SessionMessageItem } from "@/components/sessions/SessionMessageItem";

describe("SessionMessageItem truncated content (SESS-04)", () => {
  it("loads the full message on demand", async () => {
    const onLoadFull = vi.fn().mockResolvedValue("full text that was cut");
    render(
      <TooltipProvider>
        <SessionMessageItem
          message={{
            role: "assistant",
            content: "full text",
            truncatedBytes: 40_000,
          }}
          isActive={false}
          onCopy={() => {}}
          onLoadFull={onLoadFull}
        />
      </TooltipProvider>,
    );
    const button = screen.getByRole("button", {
      name: /加载完整消息|load full message/i,
    });
    fireEvent.click(button);
    await waitFor(() =>
      expect(screen.getByText("full text that was cut")).toBeInTheDocument(),
    );
    expect(onLoadFull).toHaveBeenCalledTimes(1);
  });

  it("does not offer loading for untruncated messages", () => {
    render(
      <TooltipProvider>
        <SessionMessageItem
          message={{ role: "user", content: "short" }}
          isActive={false}
          onCopy={() => {}}
          onLoadFull={vi.fn()}
        />
      </TooltipProvider>,
    );
    expect(
      screen.queryByRole("button", { name: /加载完整消息|load full message/i }),
    ).toBeNull();
  });
});
