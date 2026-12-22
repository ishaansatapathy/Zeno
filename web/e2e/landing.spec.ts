import { expect, type Page, test } from "@playwright/test";

import { checkAxe, sidewaysOverflow, watchForErrors } from "./helpers";

const SECTIONS = [
  "Recording is the easy part. Then come the chores:",
  "How it works",
  "Go live everywhere at once",
  "Edit by deleting words",
  "For anyone who explains the same thing twice",
  "Questions land on the second they are about",
  "One library for all of it",
  "What we measured",
  "Questions",
  "Record it once.",
];

/** Scrolls to the bottom a screen at a time, as a reader would, then waits for the last entrances. */
async function readToTheEnd(page: Page) {
  await page.evaluate(async () => {
    const step = Math.round(window.innerHeight * 0.45);
    for (let y = 0; y <= document.documentElement.scrollHeight; y += step) {
      window.scrollTo(0, y);
      await new Promise((r) => setTimeout(r, 60));
    }
    window.scrollTo(0, document.documentElement.scrollHeight);
  });
  // The longest one-off entrance (a row of faces, a list of ticks) takes about two seconds.
  await page.waitForTimeout(2500);
}

/** Computed values of a property for every element a selector finds. */
function computed(page: Page, selector: string, property: string) {
  return page.locator(selector).evaluateAll(
    (els, prop) => els.map((el) => getComputedStyle(el).getPropertyValue(prop)),
    property,
  );
}

test.describe("landing page", () => {
  test("says what Zeno does and where to start", async ({ page }) => {
    const errors = watchForErrors(page);
    await page.goto("/");
    await expect(page).toHaveTitle(/Zeno/);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Record it once. The link is ready when you stop.");
    const main = page.getByRole("main");
    const starts = await main.getByRole("link", { name: "Get started" }).all();
    expect(starts).toHaveLength(2);
    for (const link of starts) await expect(link).toHaveAttribute("href", "/register");
    await expect(main.getByRole("link", { name: "See how it works" })).toHaveAttribute("href", "#how");
    // Live streaming is in the first screen too, and leads down to its section.
    await expect(main.getByRole("link", { name: /^Live streaming Go live on YouTube, Twitch and Instagram/ })).toHaveAttribute("href", "#live");
    await expect(page.getByRole("banner").getByRole("link", { name: "Sign in" })).toHaveAttribute("href", "/login");
    await page.waitForLoadState("networkidle");
    expect(errors).toEqual([]);
  });

  test("describes Zeno as it is, with nothing marked as planned or coming", async ({ page }) => {
    await page.goto("/");
    // Every word a reader can get to: the text (closed answers included, scripts left out) and the
    // drawings' descriptions.
    const words = await page.evaluate(() => {
      const found: string[] = [];
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, {
        acceptNode: (node) => (node.parentElement?.closest("script, style, template") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
      });
      for (let node = walker.nextNode(); node; node = walker.nextNode()) found.push(node.textContent ?? "");
      for (const el of document.querySelectorAll("[aria-label]")) found.push(el.getAttribute("aria-label") ?? "");
      return found.join(" ");
    });
    expect(words).toContain("Go live everywhere at once");
    expect(words).not.toMatch(/\b(planned|planning|coming|upcoming|next up|not yet|soon|roadmap|drawing board)\b/i);
  });

  test("has every section, in order, and the places the menu points to", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByRole("main").getByRole("heading", { level: 2 })).toHaveText(SECTIONS);
    for (const id of ["who", "library"]) await expect(page.locator(`section#${id}`)).toHaveCount(1);
    for (const id of ["how", "live", "edit", "faq"]) {
      await expect(page.locator(`section#${id}`)).toHaveCount(1);
      await expect(page.getByRole("navigation", { name: "Main" }).getByRole("link").and(page.locator(`[href="#${id}"]`))).toHaveCount(1);
    }
    await expect(page.getByRole("contentinfo")).toContainText("Open Peeps and Open Doodles by Pablo Stanley");
  });

  test("describes the hero drawing in words, and every drawing on the page loads", async ({ page, request }) => {
    await page.goto("/");
    const scene = page.getByRole("img", { name: /A drawing of a lesson being recorded/ });
    await expect(scene).toBeVisible();
    await expect(scene).toHaveAttribute("aria-label", /720p, 360p and 144p/);
    // The live drawing and the editor say in words what they show.
    await expect(page.getByRole("img", { name: /^A drawing of the Zeno studio, live/ })).toHaveAttribute("aria-label", /YouTube and Twitch get it wide, Instagram gets it tall/);
    await expect(page.getByRole("img", { name: /^A drawing of the Zeno editor/ })).toHaveAttribute("aria-label", /with “um” struck through/);
    await readToTheEnd(page);
    const images = await page.locator("img").evaluateAll((imgs) =>
      (imgs as HTMLImageElement[]).map((img) => ({ src: img.src, alt: img.getAttribute("alt"), ok: img.complete && img.naturalWidth > 0 })),
    );
    expect(images.length).toBeGreaterThan(15);
    for (const img of images) expect(img, img.src).toEqual({ src: img.src, alt: "", ok: true });
    // Drawings placed inside the SVG scenes are <image> elements: check they are served.
    const inScenes = await page.locator("svg image").evaluateAll((els) => [...new Set(els.map((el) => el.getAttribute("href")!))]);
    expect(inScenes.length).toBeGreaterThan(3);
    for (const href of inScenes) expect((await request.get(href)).status(), href).toBe(200);
  });

  test("the hero records, stops, and sends the link, over and over", async ({ page }) => {
    await page.goto("/");
    const scene = page.locator("[data-scene='hero']");
    const opacity = (part: string) => scene.locator(`[data-h='${part}']`).evaluate((el) => Number(getComputedStyle(el).opacity));
    // It starts on the finished drawing, puts it away and starts recording.
    await expect.poll(() => opacity("rec"), { timeout: 8000 }).toBeGreaterThan(0.95);
    const clock = scene.locator("[data-h='clock']");
    await expect(clock).toHaveText(/^00:0[2-5]$/, { timeout: 4000 });
    // Stop: the link comes back, and the plane flies it over.
    await expect.poll(() => opacity("link"), { timeout: 6000 }).toBeGreaterThan(0.95);
    await expect.poll(() => opacity("rec")).toBeLessThan(0.05);
    await expect.poll(() => opacity("plane"), { timeout: 3000 }).toBeGreaterThan(0.95);
  });

  test("with reduced motion, everything is finished and still", async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto("/");
    await page.waitForLoadState("networkidle");
    const animated = await page.evaluate(() => [...document.querySelectorAll("*")].filter((el) => getComputedStyle(el).animationName !== "none").length);
    expect(animated).toBe(0);
    // Neither smooth scrolling nor any scroll-driven motion has started.
    await expect(page.locator("html")).not.toHaveClass(/lenis/);
    await expect(page.locator("[data-scene='how']")).not.toHaveAttribute("data-rail");
    await expect(page.locator(".split-line")).toHaveCount(0);
    // The end of every story shows: link copied, every chore crossed out, every comment there.
    await expect(page.locator("[data-scene='hero']").getByText("Link copied")).toBeVisible();
    expect(await computed(page, "[data-h='rec']", "opacity")).toEqual(["0"]);
    expect(new Set(await computed(page, "[data-strike]", "stroke-dashoffset"))).toEqual(new Set(["0px"]));
    expect(new Set(await computed(page, "[data-c='bubble']", "opacity"))).toEqual(new Set(["1"]));
    await expect(page.locator("[data-c='time']")).toHaveText("4:12 / 4:12");
    // Every drawing is whole: the live studio ticked and streaming, the edit made, the library full.
    for (const lines of ["[data-l='stage'] [data-line]", "[data-e='board'] [data-line]", "[data-lib='card'] [data-line]", "[data-point] [data-line]"]) {
      expect(new Set(await computed(page, lines, "stroke-dashoffset")), lines).toEqual(new Set(["0px"]));
    }
    for (const shown of [
      "[data-l='face']",
      "[data-l='go']",
      "[data-l='chip']",
      "[data-l='dot']",
      "[data-l='out']",
      "[data-l='chat']",
      "[data-e='face']",
      "[data-e='said']",
      "[data-e='clip']",
      "[data-e='caption']",
      "[data-e='lit']",
      "[data-e='tall-face']",
      "[data-e='chip']",
      "[data-lib='pop']",
      "[data-lib='row']",
    ]) {
      expect(new Set(await computed(page, shown, "opacity")), shown).toEqual(new Set(["1"]));
    }
    // The moment that was cut is gone, and only the word being said is lit.
    for (const gone of ["[data-e='piece']", "[data-e='lit-before']"]) {
      expect(new Set(await computed(page, gone, "opacity")), gone).toEqual(new Set(["0"]));
    }
  });

  test("with motion, nothing is left hidden once the page has been read", async ({ page }) => {
    const errors = watchForErrors(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");
    await expect(page.locator("html")).toHaveClass(/lenis/);
    await expect(page.locator("[data-scene='how']")).toHaveAttribute("data-rail", "");
    await readToTheEnd(page);
    for (const lines of [
      "[data-strike]",
      "[data-how='panel'] [data-part='outline'] path",
      "[data-who='person'] [data-part='outline'] path",
      "[data-c='progress']",
      "[data-m='tick']",
      "[data-l='stage'] [data-line]",
      "[data-e='board'] [data-line]",
      "[data-lib='card'] [data-line]",
      "[data-point] [data-line]",
    ]) {
      expect(new Set(await computed(page, lines, "stroke-dashoffset")), lines).toEqual(new Set(["0px"]));
    }
    for (const shown of [
      "[data-c='bubble']",
      "[data-m='item']",
      "[data-who='face']",
      "[data-l='words']",
      "[data-l='face']",
      "[data-l='go']",
      "[data-l='chip']",
      "[data-l='dot']",
      "[data-l='out']",
      "[data-l='chat']",
      "[data-point]",
      "[data-e='words']",
      "[data-e='face'] image",
      "[data-e='said']",
      "[data-e='caption']",
      "[data-e='lit']",
      "[data-e='tall-face'] image",
      "[data-e='tall-caption']",
      "[data-e='chip']",
      "[data-lib='pop']",
      "[data-lib='row']",
      "[data-lib='card'] h3",
    ]) {
      expect(new Set(await computed(page, shown, "opacity")), shown).toEqual(new Set(["1"]));
    }
    // The edit is made: the cut moment gone, the rest closed up behind it, the last word lit.
    for (const gone of ["[data-e='piece']", "[data-e='lit-before']"]) {
      expect(new Set(await computed(page, gone, "opacity")), gone).toEqual(new Set(["0"]));
    }
    const shift = (selector: string) => page.locator(selector).evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).m41);
    expect(await shift("[data-e='rest']")).toBeCloseTo(0, 1);
    expect(await shift("[data-e='playhead']")).toBeCloseTo(0, 1);
    // Every heading line has risen all the way into place.
    const offsets = await page.locator(".split-line").evaluateAll((lines) => lines.map((l) => new DOMMatrix(getComputedStyle(l).transform).m42));
    expect(offsets.length).toBeGreaterThan(7);
    expect(new Set(offsets)).toEqual(new Set([0]));
    await expect(page.locator("[data-c='time']")).toHaveText("4:12 / 4:12");
    expect(errors).toEqual([]);
  });

  test("the storyboard slides sideways only on a wide screen with motion", async ({ page }) => {
    const how = page.locator("[data-scene='how']");
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");
    await expect(page.locator("html")).toHaveClass(/lenis/);
    await expect(how).toHaveAttribute("data-rail", "");
    // A phone, and a wide window too short for frames you could read on the rail: both stack the
    // frames, and going back to a wide screen brings the rail back.
    for (const [width, height] of [
      [390, 844],
      [1280, 500],
    ] as const) {
      await page.setViewportSize({ width, height });
      await expect(how, `${width}x${height}`).not.toHaveAttribute("data-rail");
      await expect(page.locator("html")).toHaveClass(/lenis/);
      await page.setViewportSize({ width: 1280, height: 800 });
      await expect(how).toHaveAttribute("data-rail", "");
    }
    // Scrolling through the held section moves the frames to the left.
    const track = page.locator("[data-how='track']");
    const x = () => track.evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).m41);
    await how.evaluate((el) => window.scrollTo(0, el.getBoundingClientRect().top + window.scrollY + 900));
    await expect.poll(x).toBeLessThan(-300);
  });

  test("skips straight to the content from the keyboard", async ({ page }) => {
    await page.goto("/");
    await page.keyboard.press("Tab");
    const skip = page.getByRole("link", { name: "Skip to content" });
    await expect(skip).toBeFocused();
    await expect(skip).toBeInViewport();
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(/#main$/);
    await page.keyboard.press("Tab");
    await expect(page.getByRole("main").getByRole("link", { name: "Get started" }).first()).toBeFocused();
  });

  test("questions open and close from the keyboard", async ({ page }) => {
    await page.goto("/");
    const first = page.locator("[data-scene='faq'] summary").first();
    const answer = page.locator("[data-scene='faq'] details").first().locator("p");
    await expect(answer).toBeHidden();
    await first.focus();
    await page.keyboard.press("Enter");
    await expect(answer).toBeVisible();
    await expect(answer).toContainText("No.");
    await page.keyboard.press("Space");
    await expect(answer).toBeHidden();
  });

  for (const [name, width, height] of [
    ["a small phone", 320, 640],
    ["a phone", 390, 844],
    ["a tablet", 820, 1180],
    ["a laptop", 1280, 760],
    ["a wide screen", 1920, 1080],
  ] as const) {
    test(`fits ${name} (${width}px) without sideways scrolling`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await page.goto("/");
      await readToTheEnd(page);
      expect(await sidewaysOverflow(page)).toBe(0);
      // The headline is set as three lines; none of them may wrap.
      const lines = await page.getByRole("heading", { level: 1 }).locator("[class*='ink']").evaluateAll((spans) =>
        spans.map((s) => {
          const r = s.getBoundingClientRect();
          return Math.round(r.height / parseFloat(getComputedStyle(s).lineHeight));
        }),
      );
      expect(lines).toEqual([1, 1, 1]);
    });
  }

  test("phones keep both ways in, without the section links", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/");
    const banner = page.getByRole("banner");
    await expect(banner.getByRole("link", { name: "Sign in" })).toBeVisible();
    await expect(banner.getByRole("link", { name: "Get started" })).toBeVisible();
    await expect(banner.getByRole("navigation", { name: "Main" })).toBeHidden();
  });

  for (const [name, width, height] of [
    ["desktop", 1280, 800],
    ["phone", 390, 844],
  ] as const) {
    test(`meets WCAG 2.2 AA on a ${name} (axe)`, async ({ page }) => {
      await page.emulateMedia({ reducedMotion: "reduce" });
      await page.setViewportSize({ width, height });
      await page.goto("/");
      await checkAxe(page, name);
    });
  }

  test("meets WCAG 2.2 AA with motion, once read to the end (axe)", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");
    await readToTheEnd(page);
    await checkAxe(page, "desktop with motion");
  });

  test("is served with the headers the edge checks for", async ({ request }) => {
    const response = await request.get("/");
    expect(response.status()).toBe(200);
    const headers = response.headers();
    expect(headers["content-security-policy"]).toBe("frame-ancestors 'none'");
    expect(headers["x-frame-options"]).toBe("DENY");
    expect(headers["x-content-type-options"]).toBe("nosniff");
    expect(headers["x-powered-by"]).toBeUndefined();
  });
});
