import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { GithubTokenSection } from "@/components/skills/GithubTokenSection";

const m = vi.hoisted(() => ({
  status: vi.fn(),
  setToken: vi.fn(),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock("@/lib/api/skills", () => ({
  skillsApi: { getGithubTokenStatus: m.status, setGithubToken: m.setToken },
}));
vi.mock("sonner", () => ({
  toast: { success: m.toastSuccess, error: m.toastError },
}));

describe("GithubTokenSection (SKILL-F2)", () => {
  beforeEach(() => {
    for (const fn of Object.values(m)) fn.mockReset();
  });

  it("saves a trimmed token, hides it by default and never reads it back", async () => {
    m.status.mockResolvedValueOnce({ configured: false, inKeychain: false });
    m.status.mockResolvedValueOnce({ configured: true, inKeychain: true });
    m.setToken.mockResolvedValue(undefined);
    render(<GithubTokenSection />);
    await waitFor(() =>
      expect(screen.getByTestId("skill-token-status")).toHaveTextContent(
        "skills.token.notConfigured",
      ),
    );
    const input = screen.getByLabelText("skills.token.label");
    expect(input).toHaveAttribute("type", "password");
    fireEvent.change(input, { target: { value: "  ghp_abc123  " } });
    fireEvent.click(screen.getByText("common.save"));
    await waitFor(() => expect(m.setToken).toHaveBeenCalledWith("ghp_abc123"));
    await waitFor(() =>
      expect(screen.getByTestId("skill-token-status")).toHaveTextContent(
        "skills.token.configuredKeychain",
      ),
    );
    expect(
      (screen.getByLabelText("skills.token.replace") as HTMLInputElement).value,
    ).toBe("");
  });

  it("removes a configured token", async () => {
    m.status.mockResolvedValue({ configured: true, inKeychain: false });
    m.setToken.mockResolvedValue(undefined);
    render(<GithubTokenSection />);
    fireEvent.click(await screen.findByText("skills.token.remove"));
    await waitFor(() => expect(m.setToken).toHaveBeenCalledWith(null));
  });
});
