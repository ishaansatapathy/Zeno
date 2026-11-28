import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";

import { istDate } from "../components/courses/format";
import { confirmedAccount, sharedAccount, signInQuietly } from "./helpers";

test("the creator dashboard charts, searches, downloads and manages a student's access", async ({ page, browser, playwright }) => {
  const email = await sharedAccount(playwright);
  const enrollmentRequest = await playwright.request.newContext({ baseURL: "http://localhost:3000" });
  const student = await confirmedAccount(enrollmentRequest, { name: "Mira Example", role: "student" });
  await enrollmentRequest.dispose();
  await signInQuietly(page, email);

  const created = await page.request.post("/v1/courses", { data: { title: "Data systems workshop" } });
  expect(created.status(), await created.text()).toBe(201);
  const { course } = await created.json();
  const granted = await page.request.post(`/v1/courses/${course.id}/grants`, {
    data: { user: student, expires_at: `${istDate(-3)}T23:59:59+05:30` },
  });
  expect(granted.status(), await granted.text()).toBe(201);

  // The real course has no video fixture. Add known retention values to the real analytics
  // response so the chart and its equivalent data table can be exercised in the browser.
  await page.route(`**/v1/analytics/courses/${course.id}?*`, async (route) => {
    const response = await route.fetch();
    const report = await response.json();
    if (response.ok()) {
      report.lessons = [{
        lesson_id: "11111111-1111-4111-8111-111111111111", title: "Introduction to pipelines", deleted: false,
        duration_seconds: 600, views: 3, unique_viewers: 3, watch_seconds: 90, completions: 0,
        retention: Array.from({ length: 100 }, (_, i) => i < 30 ? 3 : i < 60 ? 2 : 1),
        top_dropoffs: [{ bucket: 30, time_seconds: 180, viewers_lost: 1 }],
      }];
    }
    await route.fulfill({ response, json: report });
  });

  await page.goto("/courses");
  const link = page.getByRole("link", { name: /Data systems workshop/ }).first();
  await expect(link).toBeVisible();
  await link.click();
  await expect(page.getByRole("heading", { name: "Data systems workshop" })).toBeVisible();
  await expect(page.getByText("Net revenue")).toBeVisible();
  const retention = page.getByRole("region", { name: "Lesson retention" });
  await expect(retention).toBeVisible();
  await retention.locator("svg").hover({ position: { x: 130, y: 60 } });
  await expect(retention.getByText(/% · [123] viewers/)).toBeVisible();
  await retention.getByText("Retention data").click();
  await expect(retention.getByRole("rowheader", { name: "0–1%" })).toBeVisible();
  await retention.getByText("Retention data").click();

  const roster = page.getByRole("region", { name: "Students", exact: true });
  const row = roster.getByRole("row", { name: /Mira Example/ });
  await expect(row).toBeVisible();
  await roster.getByRole("button", { name: /Watching now/ }).click();
  await expect(roster.getByText("No enrolled students are watching right now.")).toBeVisible();
  await roster.getByRole("button", { name: /Watching now/ }).click();
  await roster.getByRole("searchbox", { name: "Search students" }).fill("no results");
  await roster.getByRole("button", { name: "Search", exact: true }).click();
  await expect(roster.getByText("No students match this search.")).toBeVisible();
  await roster.getByRole("searchbox", { name: "Search students" }).fill("Mira");
  await roster.getByRole("button", { name: "Search", exact: true }).click();
  await expect(row).toBeVisible();

  const [download] = await Promise.all([
    page.waitForEvent("download"),
    roster.getByRole("button", { name: "Export CSV" }).click(),
  ]);
  expect(download.suggestedFilename()).toBe("zeno-students.csv");
  expect(await readFile(await download.path(), "utf8")).toContain(student);

  await row.getByRole("button", { name: "Extend access for Mira Example" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await row.getByRole("button", { name: "Extend access for Mira Example" }).click();
  await dialog.getByLabel("Access through (IST)").fill(istDate(-20));
  await dialog.getByRole("button", { name: "Extend access" }).click();
  await expect(roster.getByRole("status")).toContainText("Extended course access");

  await page.setViewportSize({ width: 320, height: 812 });
  await page.addScriptTag({ path: require.resolve("axe-core/axe.min.js") });
  const accessibility = await page.evaluate(async () => {
    // @ts-expect-error axe is added to the page by the script above.
    return window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"] } });
  });
  expect(accessibility.violations).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0);

  await row.getByRole("button", { name: "Revoke access for Mira Example" }).click();
  await dialog.getByLabel("Reason (optional)").fill("Completed the cohort");
  await dialog.getByRole("button", { name: "Revoke access" }).click();
  await expect(row.getByText("Revoked", { exact: true })).toBeVisible();

  const studentPage = await browser.newPage({ baseURL: "http://localhost:3000" });
  try {
    await signInQuietly(studentPage, student);
    await studentPage.goto(`/courses/${course.id}`);
    await expect(studentPage.getByText("Course analytics is available to creators.")).toBeVisible();
    await expect(studentPage.getByRole("heading", { name: course.title })).toHaveCount(0);
  } finally {
    await studentPage.close();
  }
});
