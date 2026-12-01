import { useState } from "react";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { SkillSyncMethodSettings } from "@/components/settings/SkillSyncMethodSettings";
import { seriousAxeViolations } from "../utils/axe";

function Harness({ onChange }: { onChange?: (v: string) => void }) {
  const [value, setValue] = useState("b");
  return (
    <SegmentedControl
      label="Letters"
      value={value}
      onChange={(next) => {
        setValue(next);
        onChange?.(next);
      }}
      options={[
        { value: "a", label: "A" },
        { value: "b", label: "B" },
        { value: "c", label: "C" },
      ]}
    />
  );
}

describe("SegmentedControl (CCS-1322)", () => {
  it("exposes the selection with aria-checked and one tab stop", async () => {
    render(<Harness />);
    const group = screen.getByRole("radiogroup", { name: "Letters" });
    expect(group).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "B" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByRole("radio", { name: "A" })).toHaveAttribute(
      "aria-checked",
      "false",
    );
    expect(
      screen.getAllByRole("radio").map((r) => r.getAttribute("tabindex")),
    ).toEqual(["-1", "0", "-1"]);
    expect(await seriousAxeViolations()).toEqual([]);
  });

  it("moves the selection with the arrow keys, Home and End", async () => {
    const onChange = vi.fn();
    const user = userEvent.setup();
    render(<Harness onChange={onChange} />);
    await user.tab();
    expect(screen.getByRole("radio", { name: "B" })).toHaveFocus();

    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("radio", { name: "C" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(screen.getByRole("radio", { name: "C" })).toHaveFocus();
    // Wraps around.
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("radio", { name: "A" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByRole("radio", { name: "C" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await user.keyboard("{Home}");
    expect(screen.getByRole("radio", { name: "A" })).toHaveFocus();
    expect(onChange.mock.calls.map(([v]) => v)).toEqual(["c", "a", "c", "a"]);
  });

  it("is used by the skill sync method setting", async () => {
    const onChange = vi.fn();
    render(<SkillSyncMethodSettings value="symlink" onChange={onChange} />);
    expect(
      screen.getByRole("radiogroup", { name: "settings.skillSync.title" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("radio", { name: "settings.skillSync.symlink" }),
    ).toHaveAttribute("aria-checked", "true");
    screen.getByRole("radio", { name: "settings.skillSync.symlink" }).focus();
    await userEvent.setup().keyboard("{ArrowRight}");
    expect(onChange).toHaveBeenCalledWith("copy");
  });
});
