import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { Virtualizer } from "@tanstack/react-virtual";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { SessionMessageList } from "@/components/sessions/SessionMessageList";

/** 只渲染前 n 行的最小虚拟器替身 */
const fakeVirtualizer = (n: number) =>
  ({
    getTotalSize: () => n * 40,
    getVirtualItems: () =>
      Array.from({ length: n }, (_, index) => ({
        key: index,
        index,
        start: index * 40,
      })),
    measureElement: () => {},
  }) as unknown as Virtualizer<HTMLDivElement, Element>;

const renderList = (props: Partial<Parameters<typeof SessionMessageList>[0]>) =>
  render(
    <SessionMessageList
      count={0}
      hasMore={false}
      isLoading={false}
      isFetchingMore={false}
      scrollContainerRef={null}
      virtualizer={fakeVirtualizer(0)}
      renderMessage={(i) => <p>message {i}</p>}
      {...props}
    />,
  );

describe("SessionMessageList (REF-22)", () => {
  it("shows the empty state", () => {
    renderList({});
    expect(screen.getByText("sessionManager.emptySession")).toBeInTheDocument();
  });

  it("does not render rows while loading", () => {
    renderList({ isLoading: true, count: 3, virtualizer: fakeVirtualizer(3) });
    expect(screen.queryByText("message 0")).toBeNull();
  });

  it("renders the virtual rows and marks a partial count with +", () => {
    renderList({ count: 2, hasMore: true, virtualizer: fakeVirtualizer(2) });
    expect(screen.getByText("message 0")).toBeInTheDocument();
    expect(screen.getByText("message 1")).toBeInTheDocument();
    expect(screen.getByText("2+")).toBeInTheDocument();
  });
});
