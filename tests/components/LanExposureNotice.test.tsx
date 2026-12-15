import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import i18n from "i18next";
import { LanExposureNotice } from "@/components/proxy/ProxyPanel";
import { isLoopbackListenAddress } from "@/components/proxy/listenAddress";

// CCS-024: the proxy panel tells users that clients on other devices (LAN,
// WSL, Docker) need the access token once the proxy listens beyond loopback.
describe("LanExposureNotice", () => {
  it("is shown for non-loopback listen addresses only", () => {
    expect(isLoopbackListenAddress("127.0.0.1")).toBe(true);
    expect(isLoopbackListenAddress("0.0.0.0")).toBe(false);
  });

  it("explains the token requirement and shows the token", () => {
    render(<LanExposureNotice accessToken="ccs-test-token" />);
    expect(screen.getByRole("alert")).toHaveTextContent(
      i18n.t("proxy.settings.lanExposure.title"),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Authorization: Bearer",
    );
    expect(screen.getByDisplayValue("ccs-test-token")).toBeInTheDocument();
  });
});
