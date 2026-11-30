import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { RepoManagerPanel } from "@/components/skills/RepoManagerPanel";

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({ children }: { children: ReactNode }) => (
    <div>{children}</div>
  ),
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({
    isOpen,
    message,
    onConfirm,
    onCancel,
  }: {
    isOpen: boolean;
    message: string;
    onConfirm: () => void;
    onCancel: () => void;
  }) =>
    isOpen ? (
      <div data-testid="confirm">
        <span>{message}</span>
        <button onClick={onConfirm}>confirm</button>
        <button onClick={onCancel}>cancel</button>
      </div>
    ) : null,
}));

const repo = { owner: "acme", name: "skills", branch: "main", enabled: true };

describe("RepoManagerPanel (UX-10 / UX-11 / UX-26)", () => {
  it("asks for confirmation before removing a repo", async () => {
    const onRemove = vi.fn().mockResolvedValue(undefined);
    render(
      <RepoManagerPanel
        repos={[repo]}
        skills={[]}
        onAdd={vi.fn()}
        onRemove={onRemove}
        onClose={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByTitle("common.delete"));
    expect(screen.getByTestId("confirm")).toBeInTheDocument();
    expect(onRemove).not.toHaveBeenCalled();

    fireEvent.click(screen.getByText("cancel"));
    expect(screen.queryByTestId("confirm")).not.toBeInTheDocument();
    expect(onRemove).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTitle("common.delete"));
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() =>
      expect(onRemove).toHaveBeenCalledWith("acme", "skills"),
    );
  });

  it("keeps the inputs and shows an error when adding fails", async () => {
    const onAdd = vi.fn().mockRejectedValue(new Error("boom"));
    render(
      <RepoManagerPanel
        repos={[]}
        skills={[]}
        onAdd={onAdd}
        onRemove={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    const url = screen.getByPlaceholderText("skills.repo.urlPlaceholder");
    fireEvent.change(url, {
      target: { value: "https://github.com/acme/skills" },
    });
    fireEvent.click(screen.getByText("skills.repo.add"));

    await waitFor(() => expect(onAdd).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByText("boom")).toBeInTheDocument());
    expect(url).toHaveValue("https://github.com/acme/skills");
  });

  it("rejects an invalid repo URL without calling onAdd", () => {
    const onAdd = vi.fn();
    render(
      <RepoManagerPanel
        repos={[]}
        skills={[]}
        onAdd={onAdd}
        onRemove={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    fireEvent.change(
      screen.getByPlaceholderText("skills.repo.urlPlaceholder"),
      {
        target: { value: "not-a-repo" },
      },
    );
    fireEvent.click(screen.getByText("skills.repo.add"));
    expect(onAdd).not.toHaveBeenCalled();
    expect(screen.getByText("skills.repo.invalidUrl")).toBeInTheDocument();
  });
});
