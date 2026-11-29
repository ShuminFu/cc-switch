import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryState } from "@/components/common/QueryState";

describe("QueryState (USE-17)", () => {
  it("shows an error with a working Retry button", () => {
    const onRetry = vi.fn();
    render(
      <QueryState
        isLoading={false}
        isError
        error={new Error("boom")}
        onRetry={onRetry}
      >
        <div>content</div>
      </QueryState>,
    );
    expect(screen.getByRole("alert")).toBeInTheDocument();
    expect(screen.getByText("boom")).toBeInTheDocument();
    expect(screen.queryByText("content")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button"));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });

  it("renders children when data is ready", () => {
    render(
      <QueryState isLoading={false} isError={false}>
        <div>content</div>
      </QueryState>,
    );
    expect(screen.getByText("content")).toBeInTheDocument();
  });

  it("shows a busy placeholder while loading", () => {
    const { container } = render(
      <QueryState isLoading isError={false}>
        <div>content</div>
      </QueryState>,
    );
    expect(container.querySelector('[aria-busy="true"]')).not.toBeNull();
  });
});
