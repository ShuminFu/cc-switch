import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { WebdavFields } from "@/components/settings/sync/WebdavFields";
import { S3Fields } from "@/components/settings/sync/S3Fields";

const LOCALES = [en, zh, ja, zhTW] as Record<string, any>[];

const WEBDAV_KEYS = [
  "presets.label",
  "baseUrl",
  "baseUrlPlaceholder",
  "username",
  "usernamePlaceholder",
  "password",
  "passwordPlaceholder",
  "remoteRoot",
  "remoteRootDefault",
  "profile",
  "profileDefault",
  "autoSync",
  "autoSyncHint",
];
const S3_KEYS = [
  "presets.label",
  "region",
  "bucket",
  "bucketPlaceholder",
  "accessKeyId",
  "accessKeyIdPlaceholder",
  "secretAccessKey",
  "secretAccessKeyPlaceholder",
  "endpoint",
  "endpointHint",
  "endpointPlaceholder",
  "remoteRoot",
  "remoteRootDefault",
  "profile",
  "profileDefault",
  "autoSync",
  "autoSyncHint",
  "enabled",
  "enabledHint",
];

const lookup = (obj: any, path: string) =>
  path.split(".").reduce((o, k) => o?.[k], obj);

const inputByLabel = (label: string) =>
  screen
    .getByText(label, { selector: "label" })
    .parentElement!.querySelector("input")!;

describe("sync field components (REF-21)", () => {
  it("templated keys exist in all locales", () => {
    for (const locale of LOCALES) {
      for (const k of WEBDAV_KEYS) {
        expect(
          lookup(locale.settings.webdavSync, k),
          `webdav ${k}`,
        ).toBeTruthy();
      }
      for (const k of S3_KEYS) {
        expect(lookup(locale.settings.s3Sync, k), `s3 ${k}`).toBeTruthy();
      }
    }
  });

  it("WebdavFields routes edits to the right field and masks the password", () => {
    const onFieldChange = vi.fn();
    const onBaseUrlBlur = vi.fn();
    render(
      <WebdavFields
        form={{
          baseUrl: "https://dav.example/",
          username: "u",
          password: "p",
          remoteRoot: "cc-switch-sync",
          profile: "default",
          autoSync: false,
        }}
        presetId="custom"
        disabled={false}
        onPresetChange={vi.fn()}
        onFieldChange={onFieldChange}
        onBaseUrlBlur={onBaseUrlBlur}
        onAutoSyncChange={vi.fn()}
      />,
    );
    const url = inputByLabel("settings.webdavSync.baseUrl");
    fireEvent.change(url, { target: { value: "https://x/" } });
    fireEvent.blur(url);
    fireEvent.change(inputByLabel("settings.webdavSync.username"), {
      target: { value: "bob" },
    });
    const pw = inputByLabel("settings.webdavSync.password");
    expect(pw).toHaveAttribute("type", "password");
    expect(pw).toHaveAttribute("autocomplete", "off");
    expect(onFieldChange.mock.calls).toEqual([
      ["baseUrl", "https://x/"],
      ["username", "bob"],
    ]);
    expect(onBaseUrlBlur).toHaveBeenCalledTimes(1);
  });

  it("WebdavFields shows the preset hint only for presets that have one", () => {
    const props = {
      form: {
        baseUrl: "",
        username: "",
        password: "",
        remoteRoot: "",
        profile: "",
        autoSync: false,
      },
      disabled: false,
      onPresetChange: vi.fn(),
      onFieldChange: vi.fn(),
      onBaseUrlBlur: vi.fn(),
      onAutoSyncChange: vi.fn(),
    };
    const { rerender } = render(
      <WebdavFields {...props} presetId="jianguoyun" />,
    );
    expect(
      screen.getByText("settings.webdavSync.presets.jianguoyunHint"),
    ).toBeInTheDocument();
    rerender(<WebdavFields {...props} presetId="custom" />);
    expect(
      screen.queryByText("settings.webdavSync.presets.jianguoyunHint"),
    ).not.toBeInTheDocument();
  });

  it("S3Fields routes text and toggle edits and disables inputs while busy", () => {
    const onFieldChange = vi.fn();
    const onToggleChange = vi.fn();
    render(
      <S3Fields
        values={{
          region: "",
          bucket: "",
          accessKeyId: "",
          secretAccessKey: "",
          endpoint: "",
          remoteRoot: "",
          profile: "",
          autoSync: false,
          enabled: true,
        }}
        presetId="aws-s3"
        disabled={false}
        onPresetChange={vi.fn()}
        onFieldChange={onFieldChange}
        onToggleChange={onToggleChange}
      />,
    );
    fireEvent.change(inputByLabel("settings.s3Sync.bucket"), {
      target: { value: "b" },
    });
    fireEvent.change(inputByLabel("settings.s3Sync.secretAccessKey"), {
      target: { value: "s" },
    });
    fireEvent.click(
      screen.getByRole("switch", { name: "settings.s3Sync.enabled" }),
    );
    expect(onFieldChange.mock.calls).toEqual([
      ["bucket", "b"],
      ["secretAccessKey", "s"],
    ]);
    expect(onToggleChange).toHaveBeenCalledWith("enabled", false);
    expect(inputByLabel("settings.s3Sync.secretAccessKey")).toHaveAttribute(
      "type",
      "password",
    );
  });

  it("S3Fields disables every input when busy", () => {
    render(
      <S3Fields
        values={{
          region: "",
          bucket: "",
          accessKeyId: "",
          secretAccessKey: "",
          endpoint: "",
          remoteRoot: "",
          profile: "",
          autoSync: false,
          enabled: false,
        }}
        presetId="aws-s3"
        disabled
        onPresetChange={vi.fn()}
        onFieldChange={vi.fn()}
        onToggleChange={vi.fn()}
      />,
    );
    for (const input of screen.getAllByRole("textbox")) {
      expect(input).toBeDisabled();
    }
    for (const sw of screen.getAllByRole("switch")) {
      expect(sw).toBeDisabled();
    }
  });
});
