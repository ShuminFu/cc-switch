import { describe, expect, it } from "vitest";
import {
  findDialogProblems,
  scan,
  // @ts-expect-error - plain ESM script without type declarations
} from "../../scripts/check-dialog-descriptions.mjs";

describe("dialog descriptions (A11Y-02)", () => {
  it("flags a DialogContent without a DialogDescription", () => {
    const src = `<Dialog><DialogContent className="x">
      <DialogTitle>t</DialogTitle></DialogContent></Dialog>`;
    expect(findDialogProblems(src)).toEqual([
      { line: 1, reason: "no <DialogDescription>" },
    ]);
  });

  it("flags aria-describedby={undefined} silencing", () => {
    const src = `<DialogContent aria-describedby={undefined}>
      <DialogDescription>d</DialogDescription></DialogContent>`;
    expect(findDialogProblems(src)).toEqual([
      { line: 1, reason: "aria-describedby={undefined}" },
    ]);
  });

  it("accepts a (visually hidden) description", () => {
    const src = `<DialogContent onEscapeKeyDown={() => x > 1}>
      <DialogDescription className="sr-only">d</DialogDescription>
    </DialogContent>`;
    expect(findDialogProblems(src)).toEqual([]);
  });

  it("every dialog in src/ has a description", () => {
    const { problems, dialogs } = scan();
    expect(dialogs).toBeGreaterThan(20);
    expect(problems).toEqual([]);
  });
});
