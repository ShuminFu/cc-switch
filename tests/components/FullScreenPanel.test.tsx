import { render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";

const noop = () => {};

const NestedPanels = ({
  outerOpen,
  innerOpen,
  innerMounted = true,
}: {
  outerOpen: boolean;
  innerOpen: boolean;
  innerMounted?: boolean;
}) => (
  <FullScreenPanel isOpen={outerOpen} title="outer" onClose={noop}>
    {innerMounted && (
      <FullScreenPanel isOpen={innerOpen} title="inner" onClose={noop}>
        inner content
      </FullScreenPanel>
    )}
  </FullScreenPanel>
);

describe("FullScreenPanel body scroll lock", () => {
  afterEach(() => {
    document.body.style.overflow = "";
  });

  it("locks the body while open and releases it on close", () => {
    const { rerender } = render(
      <FullScreenPanel isOpen title="panel" onClose={noop}>
        content
      </FullScreenPanel>,
    );
    expect(document.body.style.overflow).toBe("hidden");

    rerender(
      <FullScreenPanel isOpen={false} title="panel" onClose={noop}>
        content
      </FullScreenPanel>,
    );
    expect(document.body.style.overflow).toBe("");
  });

  it("keeps the outer lock when a nested panel unmounts", () => {
    const { rerender } = render(<NestedPanels outerOpen innerOpen />);
    expect(document.body.style.overflow).toBe("hidden");

    rerender(<NestedPanels outerOpen innerOpen innerMounted={false} />);
    expect(document.body.style.overflow).toBe("hidden");

    rerender(<NestedPanels outerOpen={false} innerOpen innerMounted={false} />);
    expect(document.body.style.overflow).toBe("");
  });

  it("keeps the outer lock when a nested panel closes", () => {
    const { rerender } = render(<NestedPanels outerOpen innerOpen />);

    rerender(<NestedPanels outerOpen innerOpen={false} />);
    expect(document.body.style.overflow).toBe("hidden");

    rerender(<NestedPanels outerOpen={false} innerOpen={false} />);
    expect(document.body.style.overflow).toBe("");
  });

  it("does not release another panel's lock when a closed panel unmounts", () => {
    const { rerender } = render(<NestedPanels outerOpen innerOpen={false} />);

    rerender(<NestedPanels outerOpen innerOpen={false} innerMounted={false} />);
    expect(document.body.style.overflow).toBe("hidden");
  });
});
