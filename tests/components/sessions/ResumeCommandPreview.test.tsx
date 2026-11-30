import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { ResumeCommandPreview } from "@/components/sessions/ResumeCommandPreview";

describe("ResumeCommandPreview (REF-22)", () => {
  it("shows the templated command and copies the copy value", () => {
    const onCopy = vi.fn();
    render(
      <TooltipProvider>
        <ResumeCommandPreview
          display="claude --resume abc"
          copyValue="claude --resume abc"
          onCopy={onCopy}
        />
      </TooltipProvider>,
    );
    expect(screen.getByText("claude --resume abc")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "a11y.copy" }));
    expect(onCopy).toHaveBeenCalledWith("claude --resume abc");
  });

  it("copies the fallback command when the template produced nothing", () => {
    const onCopy = vi.fn();
    render(
      <TooltipProvider>
        <ResumeCommandPreview
          display={undefined}
          copyValue="codex resume xyz"
          onCopy={onCopy}
        />
      </TooltipProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "a11y.copy" }));
    expect(onCopy).toHaveBeenCalledWith("codex resume xyz");
  });
});
