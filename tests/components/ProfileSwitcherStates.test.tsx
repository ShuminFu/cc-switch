// QA-09 finding: the "no profiles" and loading states were hidden by the
// always-listed "create from current" item.
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const queryState = vi.hoisted(() => ({
  value: {} as Record<string, unknown>,
}));

vi.mock("@/lib/query/profiles", () => {
  const mutation = () => ({ mutate: vi.fn(), isPending: false });
  return {
    useProfilesQuery: () => queryState.value,
    useApplyProfileMutation: mutation,
    useClearProfileMutation: mutation,
    useCreateProfileMutation: mutation,
    useDeleteProfileMutation: mutation,
    useRenameProfileMutation: mutation,
    useUpdateProfileMutation: mutation,
  };
});

import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";

const base = {
  isLoading: false,
  isError: false,
  error: null,
  refetch: vi.fn(),
};

function open() {
  render(<ProfileSwitcher activeApp="claude" />);
  fireEvent.click(screen.getByText("profiles.none").closest("button")!);
}

describe("ProfileSwitcher empty and loading states", () => {
  beforeEach(() => {
    // cmdk scrolls the active item into view; jsdom lacks the API.
    Element.prototype.scrollIntoView = vi.fn();
    queryState.value = { ...base, data: { profiles: [], currentIds: {} } };
  });

  it("shows the empty state next to the create item", () => {
    open();
    expect(screen.getByText("profiles.empty")).toBeInTheDocument();
    expect(screen.getByText("profiles.createFromCurrent")).toBeInTheDocument();
  });

  it("shows the loading state while profiles load", () => {
    queryState.value = { ...base, isLoading: true, data: undefined };
    open();
    expect(screen.getByRole("status")).toHaveTextContent("common.loading");
    expect(screen.queryByText("profiles.empty")).not.toBeInTheDocument();
  });

  it("shows neither once profiles exist", () => {
    queryState.value = {
      ...base,
      data: {
        profiles: [
          { id: "p1", name: "Work", payload: { providers: {}, mcp: {} } },
        ],
        currentIds: {},
      },
    };
    open();
    expect(screen.queryByText("profiles.empty")).not.toBeInTheDocument();
    expect(screen.queryByText("common.loading")).not.toBeInTheDocument();
    expect(screen.getByText("Work")).toBeInTheDocument();
  });
});
