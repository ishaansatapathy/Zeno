import { describe, expect, it } from "vitest";

import { alertText, formatDay, formatDuration, monthName, planNotice, recentMonths } from "./usage";

describe("formatDuration", () => {
  it("says whole units, the largest two", () => {
    expect(formatDuration(0)).toBe("0 s");
    expect(formatDuration(45)).toBe("45 s");
    expect(formatDuration(60)).toBe("1 min");
    expect(formatDuration(75)).toBe("1 min");
    expect(formatDuration(3600)).toBe("1 h");
    expect(formatDuration(3725)).toBe("1 h 2 min");
    expect(formatDuration(10 * 3600 + 59 * 60 + 59)).toBe("10 h 59 min");
  });

  it("does not break on what no duration can be", () => {
    expect(formatDuration(-3)).toBe("0 s");
    expect(formatDuration(Number.NaN)).toBe("0 s");
    expect(formatDuration(Number.POSITIVE_INFINITY)).toBe("0 s");
  });
});

describe("dates", () => {
  it("are the API's UTC days, whatever the browser's zone", () => {
    expect(formatDay("2026-12-03T23:59:59Z")).toBe("3 Dec 2026");
    expect(formatDay("2026-12-04T00:00:00Z")).toBe("4 Dec 2026");
    expect(monthName("2026-12")).toBe("December 2026");
  });

  it("hand back what is not a date instead of saying Invalid Date", () => {
    expect(formatDay("soon")).toBe("soon");
    expect(monthName("later")).toBe("later");
  });

  it("list the months back from now, across a year end", () => {
    expect(recentMonths(new Date("2026-12-18T10:00:00Z"), 3)).toEqual(["2026-12", "2026-11", "2026-10"]);
    expect(recentMonths(new Date("2027-01-31T23:59:59Z"), 3)).toEqual(["2027-01", "2026-12", "2026-11"]);
    expect(recentMonths(new Date("2026-03-31T00:00:00Z"), 2)).toEqual(["2026-03", "2026-02"]);
  });
});

describe("planNotice", () => {
  it("says nothing when nothing is wrong", () => {
    expect(planNotice({ stage: undefined, ends_at: undefined, restricts_at: undefined })).toBeNull();
    expect(planNotice({ stage: "current", ends_at: "2027-01-03T00:00:00Z", restricts_at: "2027-01-10T00:00:00Z" })).toBeNull();
  });

  it("tells a trial when it ends", () => {
    expect(planNotice({ stage: "trial", ends_at: "2026-12-30T00:00:00Z" })?.text).toBe("Your trial runs until 30 Dec 2026.");
  });

  it("calls a grace period calm, with the date it stops, and promises nothing is removed", () => {
    const notice = planNotice({ stage: "grace", ends_at: "2026-12-10T00:00:00Z", restricts_at: "2026-12-17T00:00:00Z" })!;
    expect(notice.tone).toBe("info");
    expect(notice.text).toContain("ended on 10 Dec 2026");
    expect(notice.text).toContain("keeps working until 17 Dec 2026");
    expect(notice.text).toContain("your viewers can keep watching");
  });

  it("says a restriction stops adding only", () => {
    const notice = planNotice({ stage: "restricted", ends_at: "2026-12-01T00:00:00Z", restricts_at: "2026-12-08T00:00:00Z" })!;
    expect(notice.tone).toBe("error");
    expect(notice.text).toContain("nothing new can be added");
    expect(notice.text).toContain("Everything you already have stays");
  });

  it("still reads whole when the API leaves a date out", () => {
    expect(planNotice({ stage: "grace" })?.text).toMatch(/^The period you paid for ended\. Nothing has changed/);
    expect(planNotice({ stage: "restricted" })?.text).toMatch(/^The period you paid for ended, so nothing new/);
  });
});

describe("alertText", () => {
  it("warns before a limit and names the consequence at it, which differs for watching", () => {
    expect(alertText({ metric: "storage_bytes", level: "warning", used: 8 * 1024 ** 2, limit: 10 * 1024 ** 2, percent: 80 })).toBe(
      "Storage: 8.0 MB of 10.0 MB (80%). You are close to what your plan includes.",
    );
    expect(alertText({ metric: "videos", level: "limit", used: 10, limit: 10, percent: 100 })).toContain("new uploads are refused");
    const watch = alertText({ metric: "watch_seconds", level: "limit", used: 7200, limit: 3600, percent: 200 });
    expect(watch).toContain("2 h of 1 h");
    expect(watch).toContain("Nothing stops anyone watching");
    expect(watch).not.toContain("refused");
  });
});
