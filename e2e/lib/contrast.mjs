// Text contrast inside the real WebView (CCS-808): WCAG contrast of every
// visible text node against its effective background (alpha-composited
// ancestor backgrounds, element opacity). Returns every sample.
export const CONTRAST_SCRIPT = String.raw`
  const parse = (c) => {
    const m = /rgba?\(([^)]+)\)/.exec(c || "");
    if (!m) return null;
    const p = m[1].split(/[\s,\/]+/).filter(Boolean).map(Number);
    return { r: p[0], g: p[1], b: p[2], a: p.length > 3 ? p[3] : 1 };
  };
  const over = (top, bottom) => {
    const a = top.a + bottom.a * (1 - top.a);
    if (a === 0) return { r: 0, g: 0, b: 0, a: 0 };
    const mix = (k) => (top[k] * top.a + bottom[k] * bottom.a * (1 - top.a)) / a;
    return { r: mix("r"), g: mix("g"), b: mix("b"), a };
  };
  const lum = ({ r, g, b }) => {
    const ch = (v) => {
      v /= 255;
      return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    };
    return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b);
  };
  const pageBg =
    parse(getComputedStyle(document.body).backgroundColor) ||
    { r: 255, g: 255, b: 255, a: 1 };
  const background = (el) => {
    const layers = [];
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      const c = parse(getComputedStyle(n).backgroundColor);
      if (c && c.a > 0) {
        layers.push(c);
        if (c.a >= 1) break;
      }
    }
    let bg = pageBg.a >= 1 ? pageBg : over(pageBg, { r: 255, g: 255, b: 255, a: 1 });
    for (let i = layers.length - 1; i >= 0; i--) bg = over(layers[i], bg);
    return bg;
  };
  const opacity = (el) => {
    let o = 1;
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      o *= Number(getComputedStyle(n).opacity || 1);
    }
    return o;
  };
  const results = [];
  const seen = new Set();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const el = node.parentElement;
    if (!el || seen.has(el) || !node.textContent.trim()) continue;
    seen.add(el);
    if (el.closest("[aria-hidden='true'], [disabled], .sr-only, script, style")) continue;
    const cs = getComputedStyle(el);
    const rect = el.getBoundingClientRect();
    if (cs.visibility !== "visible" || rect.width < 1 || rect.height < 1) continue;
    if (rect.bottom < 0 || rect.top > innerHeight || rect.right < 0 || rect.left > innerWidth) continue;
    const op = opacity(el);
    if (op < 0.1) continue;
    const fg0 = parse(cs.color);
    if (!fg0) continue;
    const bg = background(el);
    const fg = over({ ...fg0, a: fg0.a * op }, bg);
    const l1 = lum(fg);
    const l2 = lum(bg);
    const ratio = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
    const size = parseFloat(cs.fontSize);
    const large = size >= 24 || (size >= 18.66 && Number(cs.fontWeight) >= 700);
    results.push({
      text: node.textContent.trim().slice(0, 40),
      ratio: Math.round(ratio * 100) / 100,
      large,
      color: cs.color,
      background: "rgb(" + [bg.r, bg.g, bg.b].map(Math.round).join(", ") + ")",
    });
  }
  return results;
`;

/**
 * Samples the page of `app`, writes `<name>-contrast.json` and returns the
 * samples below WCAG AA (4.5:1, 3:1 for large text) and below 3:1.
 */
export async function contrastReport(app, name, dir) {
  const fs = await import("node:fs");
  const path = await import("node:path");
  const samples = await app.exec(CONTRAST_SCRIPT);
  const belowAA = samples
    .filter((x) => x.ratio < (x.large ? 3 : 4.5))
    .sort((a, b) => a.ratio - b.ratio);
  const failing = samples.filter((x) => x.ratio < 3);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(
    path.join(dir, `${name}-contrast.json`),
    JSON.stringify({ checked: samples.length, belowAA }, null, 2),
  );
  return { checked: samples.length, belowAA, failing };
}
