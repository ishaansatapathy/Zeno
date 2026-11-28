import { expect, test, type Page } from "@playwright/test";

const staffId = "00000000-0000-4000-8000-000000000001";
const accountId = "00000000-0000-4000-8000-000000000002";
const viewId = "00000000-0000-4000-8000-000000000003";
const subject = {
  id: accountId, name: "Mira Example", masked_email: "m***@example.test", role: "creator",
  verified: true, suspension: null, created_at: "2026-11-20T12:00:00Z",
};
const detail = { user: subject, courses: 1, enrollments: 0, signed_in_devices: 2 };

async function serveConsole(page: Page, role: "admin" | "support" | "student") {
  await page.route("**/v1/auth/me", (route) => route.fulfill({
    json: { user: { id: staffId, name: "Operator", role, email_verified: true } },
  }));
  await page.route(/\/v1\/admin\/users(?:\?.*)?$/, (route) => route.fulfill({ json: { users: [subject], next_cursor: null } }));
  await page.route(`**/v1/admin/users/${accountId}`, (route) => route.fulfill({ json: detail }));
}

test("admins must enter a reason before submitting moderation", async ({ page }) => {
  await serveConsole(page, "admin");
  let submission: unknown;
  await page.route(`**/v1/admin/users/${accountId}/action`, (route) => {
    submission = route.request().postDataJSON();
    return route.fulfill({ json: { view: null } });
  });
  await page.goto("/admin");
  await page.getByRole("button", { name: /Mira Example/ }).click();
  await page.getByRole("button", { name: "Suspend account" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await expect(dialog.getByRole("button", { name: "Suspend account" })).toBeDisabled();
  await dialog.getByLabel("Reason").fill("Verified policy violation");
  await dialog.getByRole("button", { name: "Suspend account" }).click();
  await expect(page.getByRole("status")).toContainText("Suspend account completed");
  expect(submission).toEqual({ action: "suspend", reason: "Verified policy violation" });
});

test("support uses a visible read-only view on a small screen", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 812 });
  const expiration = new Date(Date.now() + 10 * 60_000).toISOString();
  await serveConsole(page, "support");
  await page.route(`**/v1/admin/users/${accountId}/action`, (route) => route.fulfill({ json: { view: { id: viewId, expires_at: expiration } } }));
  await page.route(`**/v1/admin/account-views/${viewId}`, (route) => route.fulfill({
    json: { expires_at: expiration, account: detail, courses: [{ id: accountId, title: "Data systems", relationship: "owner", status: "published" }] },
  }));
  await page.route(`**/v1/admin/account-views/${viewId}/close`, (route) => route.fulfill({ status: 204 }));
  await page.goto("/admin");
  await page.getByRole("button", { name: /Mira Example/ }).click();
  await expect(page.getByRole("button", { name: "Suspend account" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Audit log" })).toHaveCount(0);
  await page.getByRole("button", { name: "Open read-only view" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Reason").fill("Checking course ownership");
  await dialog.getByRole("button", { name: "Open read-only view" }).click();
  await expect(page.getByRole("heading", { name: "Read-only account view" })).toBeVisible();
  await expect(page.getByText("Data systems")).toBeVisible();
  await expect(page.getByText(/You are signed in as staff/)).toBeVisible();
  await page.addScriptTag({ path: require.resolve("axe-core/axe.min.js") });
  const accessibility = await page.evaluate(async () => {
    // @ts-expect-error axe is added to the page above.
    return window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"] } });
  });
  expect(accessibility.violations).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);
  await page.getByRole("button", { name: "Exit account view" }).click();
  await expect(page.getByRole("heading", { name: "Accounts" })).toBeVisible();
});

test("students see the staff gate on a direct console URL", async ({ page }) => {
  await serveConsole(page, "student");
  await page.goto("/admin");
  await expect(page.getByText("This console is available to authorized staff.")).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Admin sections" })).toHaveCount(0);
});
