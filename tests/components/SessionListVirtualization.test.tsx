// PERF-12: 5,000 sessions mount only the rows in view, in the flat and the
// grouped view, while scrolling and while filtering.
import { QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { SessionManagerPage } from "@/components/sessions/SessionManagerPage";
import type { SessionMeta } from "@/types";
import { setSessionFixtures } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/components/sessions/SessionToc", () => ({
  SessionTocSidebar: () => null,
  SessionTocDialog: () => null,
}));

const VIEWPORT = 600;
const ROW = 64;
const OVERSCAN = 8;
/** Rows that fit in the viewport plus the overscan on both sides. */
const MAX_ROWS = Math.ceil(VIEWPORT / ROW) + 2 * OVERSCAN + 1;

// jsdom has no layout: give the list viewport and its rows real heights
// (the virtualizer measures offsetWidth / offsetHeight).
const heightOf = (el: HTMLElement): number => {
  if (el.dataset?.testid === "session-list-scroll") return VIEWPORT;
  if (
    el.dataset?.index !== undefined &&
    el.parentElement?.dataset?.testid === "session-list-rows"
  ) {
    return ROW;
  }
  return 0;
};
const realHeight = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "offsetHeight",
)!;
const realWidth = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "offsetWidth",
)!;
beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
    configurable: true,
    get(this: HTMLElement) {
      return heightOf(this);
    },
  });
  Object.defineProperty(HTMLElement.prototype, "offsetWidth", {
    configurable: true,
    get(this: HTMLElement) {
      return heightOf(this) ? 300 : 0;
    },
  });
});
afterAll(() => {
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", realHeight);
  Object.defineProperty(HTMLElement.prototype, "offsetWidth", realWidth);
});

function sessions(n: number): SessionMeta[] {
  return Array.from({ length: n }, (_, i) => ({
    providerId: i % 2 ? "codex" : "claude",
    sessionId: `s-${i}`,
    title: `Session ${i}${i === 4320 ? " needle" : ""}`,
    summary: `summary ${i}`,
    projectDir: `/proj/${i % 5}`,
    createdAt: i,
    lastActiveAt: 10_000 - i,
    sourcePath: `/x/${i}.jsonl`,
  }));
}

const renderedRows = () =>
  document.querySelectorAll("[data-testid=session-list-rows] > [data-index]");

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
  window.localStorage.removeItem("cc-switch.sessionManager.listViewMode");
  setSessionFixtures(sessions(5000), {});
});

function renderPage() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <SessionManagerPage appId="claude" />
    </QueryClientProvider>,
  );
}

const rowsContainer = () => screen.getByTestId("session-list-rows");
const indexes = () =>
  Array.from(renderedRows()).map((row) =>
    Number((row as HTMLElement).dataset.index),
  );

describe("virtualized session list (PERF-12)", () => {
  it("renders no more rows than fit on screen, also after scrolling", async () => {
    renderPage();
    await waitFor(() => expect(renderedRows().length).toBeGreaterThan(0));
    // 2,500 claude sessions, only a screenful mounted
    expect(renderedRows().length).toBeLessThanOrEqual(MAX_ROWS);
    expect(Math.min(...indexes())).toBe(0);

    const scroller = screen.getByTestId("session-list-scroll");
    await act(async () => {
      scroller.scrollTop = 1200 * ROW;
      fireEvent.scroll(scroller);
    });
    await waitFor(() => expect(Math.min(...indexes())).toBeGreaterThan(1100));
    expect(Math.max(...indexes())).toBeLessThan(1300);
    expect(renderedRows().length).toBeLessThanOrEqual(MAX_ROWS);
  });

  it("stays bounded while filtering", async () => {
    renderPage();
    await waitFor(() => expect(renderedRows().length).toBeGreaterThan(0));
    const searchButton = Array.from(screen.getAllByRole("button")).find((b) =>
      b.querySelector(".lucide-search"),
    )!;
    fireEvent.click(searchButton);
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "Session 1" },
    });
    await waitFor(() =>
      expect(within(rowsContainer()).getAllByText(/^Session 1/).length).toBe(
        renderedRows().length,
      ),
    );
    expect(renderedRows().length).toBeLessThanOrEqual(MAX_ROWS);

    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "needle" },
    });
    await waitFor(() => expect(renderedRows()).toHaveLength(1));
    expect(
      within(rowsContainer()).getByText(/Session 4320/),
    ).toBeInTheDocument();
  });

  it("virtualizes the grouped view too", async () => {
    const user = userEvent.setup();
    renderPage();
    await waitFor(() => expect(renderedRows().length).toBeGreaterThan(0));
    await user.click(
      screen.getByRole("combobox", { name: "sessionManager.viewModeTooltip" }),
    );
    await user.click(
      await screen.findByRole("option", {
        name: "sessionManager.viewModeGrouped",
      }),
    );
    // expand the provider and every directory of it: 2,500 sessions
    fireEvent.click(
      await screen.findByRole("button", {
        name: "sessionManager.toggleProviderGroup",
      }),
    );
    for (const button of screen.getAllByRole("button", {
      name: "sessionManager.toggleDirectoryGroup",
    })) {
      fireEvent.click(button);
    }
    await waitFor(() =>
      expect(
        screen.getAllByRole("button", {
          name: "sessionManager.toggleDirectoryGroup",
          expanded: true,
        }).length,
      ).toBeGreaterThan(0),
    );
    expect(renderedRows().length).toBeLessThanOrEqual(MAX_ROWS);
  });
});
