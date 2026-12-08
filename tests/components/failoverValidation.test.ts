import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  FAILOVER_FIELD_RANGES,
  failoverFormFromConfig,
  failoverFormFromValues,
  parseFailoverInt,
  sameFailoverForm,
  syncUneditedFailoverFields,
  validateFailoverForm,
  type FailoverField,
  type FailoverForm,
} from "@/components/proxy/failoverValidation";

const VALID_FORM: FailoverForm = {
  maxRetries: "3",
  streamingFirstByteTimeout: "60",
  streamingIdleTimeout: "120",
  nonStreamingTimeout: "600",
  circuitFailureThreshold: "5",
  circuitSuccessThreshold: "2",
  circuitTimeoutSeconds: "60",
  circuitErrorRateThreshold: "50",
  circuitMinRequests: "10",
};

const withField = (field: FailoverField, value: string): FailoverForm => ({
  ...VALID_FORM,
  [field]: value,
});

describe("validateFailoverForm", () => {
  it("accepts the default form and returns parsed values", () => {
    const result = validateFailoverForm(VALID_FORM);
    expect(result.ok).toBe(true);
    expect(result.errors).toEqual({});
    expect(result.values).toEqual({
      maxRetries: 3,
      streamingFirstByteTimeout: 60,
      streamingIdleTimeout: 120,
      nonStreamingTimeout: 600,
      circuitFailureThreshold: 5,
      circuitSuccessThreshold: 2,
      circuitTimeoutSeconds: 60,
      circuitErrorRateThreshold: 50,
      circuitMinRequests: 10,
    });
  });

  it.each([
    // Idle timeout: 0 disables it, otherwise 60-600.
    ["streamingIdleTimeout", "0", true],
    ["streamingIdleTimeout", "30", false],
    ["streamingIdleTimeout", "59", false],
    ["streamingIdleTimeout", "60", true],
    ["streamingIdleTimeout", "600", true],
    ["streamingIdleTimeout", "601", false],
    ["streamingIdleTimeout", "abc", false],
    ["streamingIdleTimeout", "-1", false],
    ["streamingIdleTimeout", "", false],
    ["streamingIdleTimeout", "60.5", false],
    ["streamingFirstByteTimeout", "0", false],
    ["streamingFirstByteTimeout", "1", true],
    ["streamingFirstByteTimeout", "120", true],
    ["streamingFirstByteTimeout", "121", false],
    ["maxRetries", "0", true],
    ["maxRetries", "10", true],
    ["maxRetries", "11", false],
    ["nonStreamingTimeout", "59", false],
    ["nonStreamingTimeout", "1200", true],
    ["circuitErrorRateThreshold", "0", true],
    ["circuitErrorRateThreshold", "100", true],
    ["circuitErrorRateThreshold", "101", false],
    ["circuitMinRequests", "4", false],
    ["circuitMinRequests", "5", true],
    ["circuitTimeoutSeconds", "0", true],
    ["circuitTimeoutSeconds", "301", false],
  ] as const)("%s = %j -> ok: %s", (field, value, ok) => {
    const result = validateFailoverForm(withField(field, value));
    expect(result.ok).toBe(ok);
    if (ok) {
      expect(result.errors[field]).toBeUndefined();
    } else {
      expect(result.errors[field]).toEqual(FAILOVER_FIELD_RANGES[field]);
      expect(Object.keys(result.errors)).toEqual([field]);
    }
  });

  it("reports every invalid field with its range", () => {
    const result = validateFailoverForm({
      ...VALID_FORM,
      maxRetries: "abc",
      streamingIdleTimeout: "30",
    });
    expect(result.ok).toBe(false);
    expect(result.errors).toEqual({
      maxRetries: { min: 0, max: 10 },
      streamingIdleTimeout: { min: 60, max: 600, allowZero: true },
    });
  });

  it("parses only plain integers", () => {
    expect(parseFailoverInt(" 42 ")).toBe(42);
    expect(parseFailoverInt("-1")).toBe(-1);
    expect(parseFailoverInt("1e3")).toBeNaN();
    expect(parseFailoverInt("")).toBeNaN();
  });

  it("en hints mention the validator bounds", () => {
    const en = JSON.parse(
      fs.readFileSync(
        path.resolve(__dirname, "../../src/i18n/locales/en.json"),
        "utf8",
      ),
    ) as { proxy: { autoFailover: Record<string, string> } };
    const hints = en.proxy.autoFailover;
    const bounds = (field: FailoverField) =>
      `${FAILOVER_FIELD_RANGES[field].min}-${FAILOVER_FIELD_RANGES[field].max}`;

    expect(hints.maxRetriesHint).toContain(bounds("maxRetries"));
    expect(hints.streamingFirstByteHint).toContain(
      bounds("streamingFirstByteTimeout"),
    );
    expect(hints.streamingIdleHint).toContain(bounds("streamingIdleTimeout"));
    expect(hints.streamingIdleHint).toContain("0 to disable");
    expect(hints.nonStreamingHint).toContain(bounds("nonStreamingTimeout"));
  });
});

describe("failover form seeding", () => {
  it("builds form strings from a stored config (error rate in percent)", () => {
    expect(
      failoverFormFromConfig({
        appType: "claude",
        enabled: true,
        autoFailoverEnabled: true,
        maxRetries: 3,
        streamingFirstByteTimeout: 60,
        streamingIdleTimeout: 120,
        nonStreamingTimeout: 600,
        circuitFailureThreshold: 5,
        circuitSuccessThreshold: 2,
        circuitTimeoutSeconds: 60,
        circuitErrorRateThreshold: 0.5,
        circuitMinRequests: 10,
      }),
    ).toEqual(VALID_FORM);
  });

  it("builds form strings from parsed values", () => {
    const form = failoverFormFromValues(
      validateFailoverForm(withField("maxRetries", " 05 ")).values,
    );
    expect(form).toEqual(withField("maxRetries", "5"));
    expect(sameFailoverForm(form, VALID_FORM)).toBe(false);
    expect(sameFailoverForm(VALID_FORM, { ...VALID_FORM })).toBe(true);
  });

  it("takes server changes only for fields the user has not edited", () => {
    const seeded = VALID_FORM;
    const form = { ...seeded, maxRetries: "5", streamingIdleTimeout: "300" };
    const next = {
      ...seeded,
      maxRetries: "4",
      circuitMinRequests: "20",
    };

    const result = syncUneditedFailoverFields(form, seeded, next);

    expect(result.synced).toEqual(["circuitMinRequests"]);
    expect(result.form).toEqual({
      ...seeded,
      maxRetries: "5",
      streamingIdleTimeout: "300",
      circuitMinRequests: "20",
    });
  });

  it("returns the same form when no unedited field changed", () => {
    const form = withField("maxRetries", "5");
    const result = syncUneditedFailoverFields(
      form,
      VALID_FORM,
      withField("maxRetries", "4"),
    );
    expect(result.synced).toEqual([]);
    expect(result.form).toBe(form);
  });
});
