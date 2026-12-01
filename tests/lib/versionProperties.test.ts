/**
 * CCS-1409: compareVersions agrees with node-semver on every valid version
 * (fast-check property test). `FC_NUM_RUNS` raises the run count; the
 * nightly workflow uses 20000.
 */
import fc from "fast-check";
import semver from "semver";
import { describe, expect, it } from "vitest";
import { compareVersions, isUpdateAvailable } from "@/lib/version";

const numRuns = Number(process.env.FC_NUM_RUNS ?? 500);

const num = fc.integer({ min: 0, max: 30 });
// Pre-release identifiers: numeric without leading zeros, or alphanumeric.
const identifier = fc.oneof(
  fc.integer({ min: 0, max: 20 }).map(String),
  fc.stringMatching(/^[A-Za-z-][0-9A-Za-z-]{0,5}$/),
);
const version = fc
  .tuple(num, num, num, fc.array(identifier, { maxLength: 3 }))
  .map(
    ([major, minor, patch, pre]) =>
      `${major}.${minor}.${patch}${pre.length ? `-${pre.join(".")}` : ""}`,
  );

const sign = (n: number) => (n > 0 ? 1 : n < 0 ? -1 : 0);

describe("compareVersions (property)", () => {
  it("orders like node-semver", () => {
    fc.assert(
      fc.property(version, version, (a, b) => {
        expect(semver.valid(a)).not.toBeNull();
        expect(sign(compareVersions(a, b))).toBe(semver.compare(a, b));
      }),
      { numRuns },
    );
  });

  it("is antisymmetric and reflexive", () => {
    fc.assert(
      fc.property(version, version, (a, b) => {
        expect(sign(compareVersions(a, b))).toBe(
          0 - sign(compareVersions(b, a)) || 0,
        );
        expect(compareVersions(a, a)).toBe(0);
      }),
      { numRuns },
    );
  });

  it("reports an update only for a strictly newer version", () => {
    fc.assert(
      fc.property(version, version, (current, latest) => {
        expect(isUpdateAvailable(current, latest)).toBe(
          semver.gt(latest, current),
        );
      }),
      { numRuns },
    );
  });
});
