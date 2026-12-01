import { describe, expect, it } from "vitest";
import { quotaBandsForChart } from "@/components/usage/quotaBands";

const hour = 3600;
const points = Array.from({ length: 24 }, (_, i) => ({
  ts: 1_000_000 + i * hour,
  label: `h${i}`,
}));

const win = (startTs: number, endTs: number, current = true) => ({
  appType: "claude",
  tier: "five_hour",
  startTs,
  endTs,
  current,
  utilization: current ? 40 : null,
  spendUsd: "1.000000",
});

describe("quotaBandsForChart", () => {
  it("spans the buckets that overlap the window", () => {
    // 2.5h .. 7.5h → buckets h2..h7
    const [band] = quotaBandsForChart(
      points,
      [win(1_000_000 + 2.5 * hour, 1_000_000 + 7.5 * hour)],
      hour,
    );
    expect(band.x1).toBe("h2");
    expect(band.x2).toBe("h7");
  });

  it("drops windows outside the chart and clips partial ones", () => {
    const bands = quotaBandsForChart(
      points,
      [
        win(0, 500_000, false),
        win(1_000_000 + 20 * hour, 1_000_000 + 40 * hour),
      ],
      hour,
    );
    expect(bands).toHaveLength(1);
    expect(bands[0].x1).toBe("h20");
    expect(bands[0].x2).toBe("h23");
  });

  it("returns nothing for an empty chart", () => {
    expect(quotaBandsForChart([], [win(0, 1)], hour)).toEqual([]);
  });
});
