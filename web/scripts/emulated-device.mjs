// How the public pages load on a slow phone, as far as a desktop browser can imitate one.
//
//   node scripts/emulated-device.mjs [--base http://localhost:3000] [--runs 5] [--profile slow-4g|fast-3g|none]
//
// It opens each page in Chromium with a phone's screen, touch, user agent, a throttled network (Chrome's own
// "Slow 4G" and "Fast 3G" presets) and a CPU slowed four times (the usual stand-in for a low-end Android), with a cold
// cache every time, and reports the median of the runs: time to first byte, first and largest paint, load, and how
// many bytes of script and in total were fetched.
//
// What this is NOT: a phone. The CPU is the host's, slowed by a multiplier; there is no real GPU, memory pressure,
// thermal throttling, WebView, or Safari (this machine has Chromium only). The numbers are for comparing one build of
// the site with another, and for noticing that a page got heavy; the device matrix in docs/runbooks/device-testing.md is
// what says how it feels on a real handset.

import { chromium } from "@playwright/test";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at >= 0 ? args[at + 1] : fallback;
};
const BASE = option("base", "http://localhost:3000");
const RUNS = Number(option("runs", "5"));
const PROFILE = option("profile", "slow-4g");
const CPU = Number(option("cpu", "4"));

// Chrome DevTools' presets (bytes per second; latency in ms is the round trip).
const PROFILES = {
  "slow-4g": { downloadThroughput: (1.6 * 1024 * 1024) / 8, uploadThroughput: (750 * 1024) / 8, latency: 150 },
  "fast-3g": { downloadThroughput: (1.6 * 1024 * 1024) / 8, uploadThroughput: (750 * 1024) / 8, latency: 562.5 },
  none: null,
};
if (!(PROFILE in PROFILES)) {
  console.error(`--profile must be one of ${Object.keys(PROFILES).join(", ")}`);
  process.exit(2);
}

// The pages a visitor can open without signing in. (A share page, /s/<code>, needs a link that exists: pass --page.)
const PAGES = args.includes("--page") ? [option("page", "/")] : ["/", "/login", "/register"];
// A mid-range Android in Chrome: a 412 x 915 screen at 2.625 device pixels per CSS pixel.
const PHONE = {
  viewport: { width: 412, height: 915 },
  deviceScaleFactor: 2.625,
  isMobile: true,
  hasTouch: true,
  userAgent:
    "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36",
};

const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
};

async function measure(browser, path) {
  const context = await browser.newContext(PHONE);
  const page = await context.newPage();
  const client = await context.newCDPSession(page);
  await client.send("Network.enable");
  await client.send("Network.setCacheDisabled", { cacheDisabled: true });
  if (PROFILES[PROFILE]) await client.send("Network.emulateNetworkConditions", { offline: false, ...PROFILES[PROFILE] });
  await client.send("Emulation.setCPUThrottlingRate", { rate: CPU });

  let scriptBytes = 0;
  let totalBytes = 0;
  const types = new Map();
  client.on("Network.requestWillBeSent", (e) => types.set(e.requestId, e.type));
  client.on("Network.loadingFinished", (e) => {
    totalBytes += e.encodedDataLength;
    if (types.get(e.requestId) === "Script") scriptBytes += e.encodedDataLength;
  });

  await page.addInitScript(() => {
    window.__lcp = 0;
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) window.__lcp = entry.startTime;
    }).observe({ type: "largest-contentful-paint", buffered: true });
  });
  const failed = [];
  page.on("requestfailed", (r) => failed.push(r.url()));
  const response = await page.goto(BASE + path, { waitUntil: "load", timeout: 120_000 });
  // Script and data can keep arriving after `load` (code split by route, the page's own requests), and the largest paint
  // can move: wait until the network is quiet, then a moment more, so every run counts the same bytes.
  await page.waitForLoadState("networkidle", { timeout: 60_000 });
  await page.waitForTimeout(1000);
  const timing = await page.evaluate(() => {
    const nav = performance.getEntriesByType("navigation")[0];
    const fcp = performance.getEntriesByName("first-contentful-paint")[0];
    return { ttfb: nav.responseStart, fcp: fcp ? fcp.startTime : 0, lcp: window.__lcp, load: nav.loadEventEnd };
  });
  await context.close();
  return { status: response?.status() ?? 0, ...timing, scriptKB: scriptBytes / 1024, totalKB: totalBytes / 1024, failed: failed.length };
}

const browser = await chromium.launch();
console.log(`${PROFILE}, CPU x${CPU}, cold cache, median of ${RUNS} runs, ${BASE}`);
console.log("page".padEnd(11), "status", "ttfb".padStart(6), "fcp".padStart(7), "lcp".padStart(7), "load".padStart(7), "script KB".padStart(10), "total KB".padStart(9));
let bad = 0;
for (const path of PAGES) {
  const runs = [];
  for (let i = 0; i < RUNS; i += 1) runs.push(await measure(browser, path));
  const pick = (key) => median(runs.map((r) => r[key]));
  const status = runs.every((r) => r.status === 200) ? "200" : "!" + runs.map((r) => r.status).join("/");
  if (status !== "200" || runs.some((r) => r.failed > 0)) bad += 1;
  console.log(
    path.padEnd(11),
    status.padEnd(6),
    `${pick("ttfb").toFixed(0)}`.padStart(6),
    `${pick("fcp").toFixed(0)}`.padStart(7),
    `${pick("lcp").toFixed(0)}`.padStart(7),
    `${pick("load").toFixed(0)}`.padStart(7),
    pick("scriptKB").toFixed(0).padStart(10),
    pick("totalKB").toFixed(0).padStart(9),
  );
}
console.log("(times in ms)");
await browser.close();
process.exit(bad ? 1 : 0);
