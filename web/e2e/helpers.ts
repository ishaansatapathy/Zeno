import { expect, type Page } from "@playwright/test";

const axeSource = require.resolve("axe-core/axe.min.js");

type Violation = { id: string; impact: string | null; help: string; nodes: string[] };

/** Fails with every WCAG 2.2 A/AA problem axe finds on the page as it is now. */
export async function checkAxe(page: Page, where: string) {
  await page.addScriptTag({ path: axeSource });
  const violations: Violation[] = await page.evaluate(async () => {
    const axe = (window as unknown as { axe: { run: (ctx: Document, opts: object) => Promise<{ violations: { id: string; impact: string | null; help: string; nodes: { target: string[] }[] }[] }> } }).axe;
    const result = await axe.run(document, {
      runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"] },
    });
    return result.violations.map((v) => ({ id: v.id, impact: v.impact, help: v.help, nodes: v.nodes.map((n) => n.target.join(" ")) }));
  });
  expect(violations, `${where}:\n${JSON.stringify(violations, null, 2)}`).toEqual([]);
}

/**
 * Collects console errors and warnings and failed requests from the moment it is called. Warnings
 * count: GSAP's "target not found", for one, means a scene is animating something that is not there.
 */
export function watchForErrors(page: Page) {
  const errors: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error" || m.type() === "warning") errors.push(`console ${m.type()}: ${m.text()}`);
  });
  page.on("pageerror", (e) => errors.push(`page: ${e.message}`));
  page.on("requestfailed", (r) => errors.push(`request: ${r.url()} ${r.failure()?.errorText ?? ""}`));
  page.on("response", (r) => {
    if (r.status() >= 400) errors.push(`response: ${r.status()} ${r.url()}`);
  });
  return errors;
}

/** How far the page can be scrolled sideways; 0 means it fits. */
export function sidewaysOverflow(page: Page) {
  return page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
}
