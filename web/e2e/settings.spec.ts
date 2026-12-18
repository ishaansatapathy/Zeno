import { expect, test, type Page } from "@playwright/test";

import { PASSWORD, alertOf, confirmedAccount, processingVideo, sharedAccount, signIn, signInQuietly } from "./helpers";
import { deletionMailCount, mailedDeletionToken } from "./mail";

const NEW_PASSWORD = "a different long passphrase";

let sharedEmail: Promise<string> | null = null;

/**
 * Signing up is limited to ten a hour from one address, and a suite that made an account for each test would spend
 * the allowance of every spec after it. So the tests here share one account, put back to its name each time, and
 * only the one that changes the password makes its own.
 */
async function settings(page: Page, request: Parameters<typeof confirmedAccount>[0], options: { own?: boolean } = {}) {
  const email = options.own ? await confirmedAccount(request, { name: "Asha Rao" }) : await (sharedEmail ??= confirmedAccount(request, { name: "Asha Rao" }));
  await signInQuietly(page, email);
  if (!options.own) {
    const named = await page.request.patch("/v1/auth/me", { data: { name: "Asha Rao" } });
    expect(named.status()).toBe(200);
  }
  await page.goto("/settings");
  await expect(page.getByRole("heading", { level: 1 })).toContainText("settings.");
  return email;
}

test("the settings say how much is used, and what a deleted video gives back", async ({ page, request }) => {
  await settings(page, request);
  const meter = page.getByRole("progressbar", { name: "Storage used" });
  await expect(meter).toHaveAttribute("aria-valuetext", /^0 bytes of \d/);
  await expect(page.getByText("0 videos counted")).toBeVisible();

  const video = await processingVideo(page);
  await page.reload();
  await expect(meter).toHaveAttribute("aria-valuetext", /^1\.0 MB of /);
  await expect(page.getByText("1 video counted")).toBeVisible();
  // Any use at all shows, however small beside the allowance.
  await expect(meter).toHaveAttribute("aria-valuenow", "1");

  const removed = await page.request.delete(`/v1/videos/${video}`);
  expect(removed.status()).toBe(204);
  await page.reload();
  await expect(meter).toHaveAttribute("aria-valuetext", /^0 bytes of /);
});

test("a full allowance is said plainly, with the way out", async ({ page, request }) => {
  await page.route("**/v1/me/storage", (route) =>
    route.fulfill({ json: { storage: { used_bytes: 25 * 1024 ** 3, quota_bytes: 25 * 1024 ** 3, remaining_bytes: 0, videos: 12 } } }),
  );
  await settings(page, request);
  const meter = page.getByRole("progressbar", { name: "Storage used" });
  await expect(meter).toHaveAttribute("aria-valuenow", "100");
  await expect(meter).toHaveAttribute("aria-valuetext", "25.0 GB of 25.0 GB");
  await expect(page.getByText("12 videos counted")).toBeVisible();
  await expect(page.getByRole("status").filter({ hasText: "Your storage is full" })).toContainText("still kept on your computer");
  await page.getByRole("link", { name: "Delete what you no longer need" }).click();
  await expect(page).toHaveURL(/\/library$/);
});

test("when the numbers cannot be had, it says so and tries again on request", async ({ page, request }) => {
  let failing = true;
  await page.route("**/v1/me/storage", (route) =>
    failing ? route.fulfill({ status: 503, json: { error: { code: "unavailable", message: "x" } } }) : route.continue(),
  );
  await settings(page, request);
  await expect(alertOf(page)).toContainText("Zeno is busy right now");
  failing = false;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("progressbar", { name: "Storage used" })).toBeVisible();
  await expect(alertOf(page)).toHaveCount(0);
});

const GIB = 1024 ** 3;

function planBody(over: Record<string, unknown> = {}) {
  return {
    plan: {
      id: "pro",
      name: "Pro",
      status: "active",
      ends_at: "2026-12-10T00:00:00Z",
      stage: "grace",
      restricts_at: "2026-12-17T00:00:00Z",
      limits: { storage_bytes: 50 * GIB, videos: 100, workspace_people: 25, watch_seconds_monthly: 36000 },
      usage: { storage_bytes: GIB, videos: 3 },
      ...over,
    },
  };
}

function usageBody(over: Record<string, unknown> = {}) {
  return {
    usage: {
      month: "2026-12",
      as_of: "2026-12-18T07:00:00Z",
      watch: { total_seconds: 7200, projected_seconds: 30000, delivery_estimate: { at_lowest_quality_bytes: 223_200_000, at_highest_quality_bytes: 2_635_200_000 } },
      transcode_media_seconds: 900,
      storage_bytes_latest: GIB,
      storage_bytes_peak: 2 * GIB,
      videos_latest: 3,
      daily: [
        { day: "2026-12-16", watch_seconds: 0, storage_bytes: GIB, videos: 3, transcode_media_seconds: 0 },
        { day: "2026-12-17", watch_seconds: 3600, storage_bytes: GIB, videos: 3, transcode_media_seconds: 900 },
        { day: "2026-12-18", watch_seconds: 3600, storage_bytes: GIB, videos: 3, transcode_media_seconds: 0 },
      ],
      alerts: [],
      ...over,
    },
  };
}

test("the plan says what it is, with nothing alarming when nothing is wrong", async ({ page, request }) => {
  await settings(page, request);
  const real = (await (await page.request.get("/v1/me/plan")).json()).plan;
  const panel = page.getByRole("region", { name: "Plan", exact: true });
  await expect(panel).toContainText(real.name);
  await expect(panel.getByText("Videos")).toBeVisible();
  await expect(alertOf(page)).toHaveCount(0);
});

test("a period that has ended is said calmly in its grace, and plainly once restricted", async ({ page, request }) => {
  await page.route("**/v1/me/plan", (route) => route.fulfill({ json: planBody() }));
  await settings(page, request);
  const panel = page.getByRole("region", { name: "Plan", exact: true });
  const grace = panel.getByRole("status").filter({ hasText: "ended on 10 Dec 2026" });
  await expect(grace).toContainText("keeps working until 17 Dec 2026");
  await expect(grace).toContainText("your viewers can keep watching");
  await expect(panel).toContainText("Pro");
  await expect(panel).toContainText("50.0 GB");
  await expect(panel).toContainText("10 h");
  await expect(alertOf(page)).toHaveCount(0);

  await page.unroute("**/v1/me/plan");
  await page.route("**/v1/me/plan", (route) => route.fulfill({ json: planBody({ stage: "restricted", ends_at: "2026-12-01T00:00:00Z", restricts_at: "2026-12-08T00:00:00Z" }) }));
  await page.reload();
  await expect(alertOf(page)).toContainText("nothing new can be added until a payment is recorded");
  await expect(alertOf(page)).toContainText("Everything you already have stays");
});

test("a plan that is current and paid says until when, and a plan with no caps says so", async ({ page, request }) => {
  await page.route("**/v1/me/plan", (route) =>
    route.fulfill({ json: planBody({ stage: "current", ends_at: "2027-01-03T00:00:00Z", restricts_at: "2027-01-10T00:00:00Z", limits: { storage_bytes: GIB, workspace_people: 50 } }) }),
  );
  await settings(page, request);
  const panel = page.getByRole("region", { name: "Plan", exact: true });
  await expect(panel).toContainText("paid until 3 Jan 2027");
  await expect(panel).toContainText("No cap");
  await expect(panel).toContainText("No amount set");
  await expect(alertOf(page)).toHaveCount(0);
});

test("the usage says what was watched and kept, with the data sent as an estimate and alerts that name their consequence", async ({ page, request }) => {
  await page.route("**/v1/me/usage**", (route) =>
    route.fulfill({
      json: usageBody({
        alerts: [
          { metric: "videos", level: "limit", used: 100, limit: 100, percent: 100 },
          { metric: "watch_seconds", level: "limit", used: 7200, limit: 3600, percent: 200 },
        ],
      }),
    }),
  );
  await settings(page, request);
  const panel = page.getByRole("region", { name: "Usage", exact: true });
  await expect(panel).toContainText("Watched");
  await expect(panel).toContainText("2 h");
  await expect(panel).toContainText("8 h 20 min");
  await expect(panel).toContainText("212.9 MB to 2.5 GB");
  await expect(panel).toContainText("not a measurement");
  await expect(panel.getByRole("listitem").filter({ hasText: "Videos: 100 of 100" })).toContainText("new uploads are refused");
  await expect(panel.getByRole("listitem").filter({ hasText: "Watch time:" })).toContainText("Nothing stops anyone watching");
  // Only days with something in them, newest first.
  const rows = panel.getByRole("row");
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(1)).toContainText("18 Dec 2026");
  await expect(rows.nth(2)).toContainText("17 Dec 2026");
});

test("choosing another month asks for that month, and a month with nothing says so in numbers", async ({ page, request }) => {
  const asked: string[] = [];
  await page.route("**/v1/me/usage**", (route) => {
    const month = new URL(route.request().url()).searchParams.get("month") ?? "";
    asked.push(month);
    route.fulfill({
      json: usageBody({
        month,
        watch: { total_seconds: 0, projected_seconds: null, delivery_estimate: { at_lowest_quality_bytes: 0, at_highest_quality_bytes: 0 } },
        daily: [],
        storage_bytes_latest: 0,
        storage_bytes_peak: 0,
        videos_latest: 0,
        transcode_media_seconds: 0,
      }),
    });
  });
  await settings(page, request);
  const panel = page.getByRole("region", { name: "Usage", exact: true });
  await expect(panel.getByLabel("Month").locator("option")).toHaveCount(6);
  await expect.poll(() => asked.length).toBeGreaterThan(0);
  const first = asked.at(-1)!;
  expect(first).toMatch(/^\d{4}-\d{2}$/);

  const second = await panel.getByLabel("Month").locator("option").nth(1).getAttribute("value");
  await panel.getByLabel("Month").selectOption(second!);
  await expect.poll(() => asked.at(-1)).toBe(second);
  await expect(panel).toContainText("0 s");
  await expect(panel).toContainText("0 bytes");
  await expect(panel.getByRole("table")).toHaveCount(0);
});

test("when the usage cannot be had, it says so and tries again on request", async ({ page, request }) => {
  let failing = true;
  await page.route("**/v1/me/usage**", (route) =>
    failing ? route.fulfill({ status: 503, json: { error: { code: "unavailable", message: "x" } } }) : route.continue(),
  );
  await settings(page, request);
  await expect(alertOf(page)).toContainText("Zeno is busy right now");
  failing = false;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(alertOf(page)).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Usage", exact: true })).toContainText("Watched");
});

test("a person renames themselves, and the new name is what is kept", async ({ page, request }) => {
  await settings(page, request);
  const header = page.getByRole("link", { name: /^Settings, / });
  await expect(header).toContainText("Asha Rao");

  await page.getByRole("textbox", { name: "Name", exact: true }).fill("Asha Roy");
  await page.getByRole("button", { name: "Save name" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Name saved." })).toBeVisible();
  // The bar already says it, without asking again.
  await expect(page.getByRole("link", { name: "Settings, Asha Roy" })).toBeVisible();

  await page.reload();
  await expect(page.getByRole("textbox", { name: "Name", exact: true })).toHaveValue("Asha Roy");
  const me = await (await page.request.get("/v1/auth/me")).json();
  expect(me.user.name).toBe("Asha Roy");
});

test("a name that cannot be kept is said so before anything is sent", async ({ page, request }) => {
  await settings(page, request);
  let sent = 0;
  await page.route("**/v1/auth/me", (route) => {
    if (route.request().method() === "PATCH") sent += 1;
    return route.continue();
  });
  await page.getByRole("textbox", { name: "Name", exact: true }).fill("A");
  await page.getByRole("button", { name: "Save name" }).click();
  await expect(page.getByText("Name must be 2 to 80 characters.")).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Name", exact: true })).toBeFocused();
  expect(sent).toBe(0);
  // The same name again is not a change.
  await page.getByRole("textbox", { name: "Name", exact: true }).fill("Asha Rao");
  await page.getByRole("button", { name: "Save name" }).click();
  await expect(page.getByRole("status").filter({ hasText: "That is already your name." })).toBeVisible();
  expect(sent).toBe(0);
});

test("deleting an account asks for the password, then the emailed link, and can be cancelled while it waits", async ({ page, playwright }) => {
  // A student: this tests the steps, not the blockers (a creator with media still processing is told to wait, which the
  // API tests cover). The shared account is borrowed, so the test ends with the deletion cancelled.
  const email = await sharedAccount(playwright, "student");
  await signInQuietly(page, email);
  await page.goto("/settings");
  await expect(page.getByRole("heading", { level: 1 })).toContainText("settings.");
  const section = page.getByRole("region", { name: "Delete account" });

  // A wrong password is refused, and nothing is mailed.
  const before = deletionMailCount(email);
  await section.getByLabel("Password to confirm deletion").fill("not the password at all");
  await section.getByRole("button", { name: "Request account deletion" }).click();
  await expect(alertOf(page)).toBeVisible();
  expect(deletionMailCount(email)).toBe(before);

  // The right password sends a link; the link, opened while signed in, asks once more.
  await section.getByLabel("Password to confirm deletion").fill(PASSWORD);
  await section.getByRole("button", { name: /Request account deletion|Resend confirmation/ }).click();
  await expect(section.getByText("Check your email for the confirmation link.")).toBeVisible();
  const token = await mailedDeletionToken(email, before);
  await page.goto(`/settings#confirm-deletion=${token}`);
  await expect(page.getByRole("heading", { level: 1 })).toContainText("settings.");
  await page.getByRole("button", { name: "Confirm account deletion" }).click();
  await expect(page.getByText(/Deletion scheduled for/)).toBeVisible();

  // Changed their mind inside the fourteen days: it is off, and the account is as it was.
  await page.getByRole("button", { name: "Cancel deletion" }).click();
  await expect(page.getByLabel("Password to confirm deletion")).toBeVisible();
  await expect(page.getByText(/Deletion scheduled for/)).toHaveCount(0);
});

test("changing the password asks for the old one, then signs the person out everywhere", async ({ page, request, browser }) => {
  const email = await settings(page, request, { own: true });
  // Somewhere else the same account is signed in.
  const elsewhere = await browser.newContext({ baseURL: "http://localhost:3000" });
  const other = await elsewhere.newPage();
  await signInQuietly(other, email);
  expect((await other.request.get("/v1/auth/me")).status()).toBe(200);

  // Typed wrongly: told on the field, and still signed in.
  await page.getByLabel("Current password").fill("not the password at all");
  await page.getByLabel("New password", { exact: true }).fill(NEW_PASSWORD);
  await page.getByLabel("Type the new one again").fill(NEW_PASSWORD);
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByText("That is not your current password.")).toBeVisible();
  await expect(page.getByLabel("Current password")).toBeFocused();
  await expect(page).toHaveURL(/\/settings$/);

  // The form's own checks come first and send nothing.
  await page.getByLabel("Current password").fill(PASSWORD);
  await page.getByLabel("Type the new one again").fill("something else entirely");
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByText("The two passwords don't match.")).toBeVisible();
  await page.getByLabel("New password", { exact: true }).fill(PASSWORD);
  await page.getByLabel("Type the new one again").fill(PASSWORD);
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page.getByText("Choose a password you are not using now.")).toBeVisible();

  await page.getByLabel("New password", { exact: true }).fill(NEW_PASSWORD);
  await page.getByLabel("Type the new one again").fill(NEW_PASSWORD);
  await page.getByRole("button", { name: "Change password" }).click();
  await expect(page).toHaveURL(/\/login\?arrival=password-changed$/);
  await expect(page.getByRole("status")).toContainText("signed out everywhere");

  // Here, and the other place, nobody is signed in any more; the old password is dead and the new one is not.
  expect((await page.request.get("/v1/auth/me")).status()).toBe(401);
  expect((await other.request.get("/v1/auth/me")).status()).toBe(401);
  await elsewhere.close();
  await signIn(page, email);
  await expect(alertOf(page)).toContainText("don't match");
  await signIn(page, email, NEW_PASSWORD);
  await expect(page).toHaveURL(/\/library$/);
});

/** Accessibility rules and no sideways scroll, on whatever the page shows now. */
async function checkAxe(page: Page, where: string) {
  await page.addScriptTag({ path: require.resolve("axe-core/axe.min.js") });
  const result = await page.evaluate(() =>
    // @ts-expect-error axe is added to the page by the script above
    window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "best-practice"] } }),
  );
  const summary = result.violations.map((v: { id: string; help: string; nodes: { target: string[] }[] }) => `${v.id}: ${v.help} (${v.nodes.map((n) => n.target.join(" ")).join(", ")})`);
  expect(summary, where).toEqual([]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow, `${where} overflows`).toBeLessThanOrEqual(0);
}

test("the settings pass axe at desktop and phone size, with and without something to say", async ({ page, request }) => {
  await settings(page, request);

  const axe = (where: string) => checkAxe(page, where);

  for (const [name, size] of [
    ["desktop", { width: 1280, height: 800 }],
    ["phone", { width: 390, height: 844 }],
  ] as const) {
    await page.setViewportSize(size);
    await page.goto("/settings");
    await expect(page.getByRole("progressbar", { name: "Storage used" })).toBeVisible();
    await axe(`the settings at ${name} size`);

    await page.getByRole("textbox", { name: "Name", exact: true }).fill("A");
    await page.getByRole("button", { name: "Save name" }).click();
    await page.getByLabel("Current password").fill("x");
    await page.getByLabel("New password", { exact: true }).fill("short");
    await page.getByRole("button", { name: "Change password" }).click();
    await expect(page.getByText("Password must be at least 10 characters.")).toBeVisible();
    await axe(`the settings with problems at ${name} size`);
  }
});

test("the plan and usage panels pass axe with a notice, alerts and a table to show", async ({ page, request }) => {
  await page.route("**/v1/me/plan", (route) => route.fulfill({ json: planBody({ stage: "restricted", ends_at: "2026-12-01T00:00:00Z", restricts_at: "2026-12-08T00:00:00Z" }) }));
  await page.route("**/v1/me/usage**", (route) =>
    route.fulfill({
      json: usageBody({
        alerts: [
          { metric: "storage_bytes", level: "warning", used: 42 * GIB, limit: 50 * GIB, percent: 84 },
          { metric: "videos", level: "limit", used: 100, limit: 100, percent: 100 },
        ],
      }),
    }),
  );
  await settings(page, request);
  for (const [name, size] of [
    ["desktop", { width: 1280, height: 800 }],
    ["phone", { width: 390, height: 844 }],
  ] as const) {
    await page.setViewportSize(size);
    await page.goto("/settings");
    await expect(page.getByRole("region", { name: "Usage", exact: true }).getByRole("table")).toBeVisible();
    await expect(page.getByRole("region", { name: "Plan", exact: true }).getByRole("alert")).toBeVisible();
    await checkAxe(page, `the plan and usage at ${name} size`);
  }
});
