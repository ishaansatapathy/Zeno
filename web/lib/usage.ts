// What the plan and usage panels say, as plain functions so every sentence can be tested without a page.
// Days and months are UTC, as the API counts them: a creator in another timezone sees the API's day.

import type { Schemas } from "./api/client";
import { formatBytes } from "./bytes";

type Plan = Schemas["PlanResponse"];
type Alert = Schemas["UsageAlert"];

/** `75` is "1 min", `3725` is "1 h 2 min", `45` is "45 s". Whole units only: this is a rough size, not a stopwatch. */
export function formatDuration(seconds: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  if (total < 60) return `${total} s`;
  const minutes = Math.floor(total / 60);
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest === 0 ? `${hours} h` : `${hours} h ${rest} min`;
}

const DAY = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
const MONTH = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric", timeZone: "UTC" });

/** `2026-12-03T05:00:00Z` is "3 Dec 2026". Anything that is not a date is returned as it came, never "Invalid Date". */
export function formatDay(value: string): string {
  const at = new Date(value);
  return Number.isNaN(at.getTime()) ? value : DAY.format(at);
}

/** `2026-12` is "December 2026". */
export function monthName(month: string): string {
  const at = new Date(`${month}-01T00:00:00Z`);
  return Number.isNaN(at.getTime()) ? month : MONTH.format(at);
}

/** The current UTC month and the `count - 1` before it, newest first, as `YYYY-MM`. */
export function recentMonths(now: Date, count: number): string[] {
  const months: string[] = [];
  for (let back = 0; back < count; back += 1) {
    const at = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() - back, 1));
    months.push(`${at.getUTCFullYear()}-${String(at.getUTCMonth() + 1).padStart(2, "0")}`);
  }
  return months;
}

export interface PlanNotice {
  tone: "info" | "error";
  text: string;
}

/**
 * What a creator should be told about where their plan stands, or nothing when there is nothing to say. Never
 * promises more than the API does: a restriction stops adding things, and nothing is removed or interrupted.
 */
export function planNotice(plan: Pick<Plan, "stage" | "ends_at" | "restricts_at">): PlanNotice | null {
  const ended = plan.ends_at ? formatDay(plan.ends_at) : null;
  switch (plan.stage) {
    case "trial":
      return ended ? { tone: "info", text: `Your trial runs until ${ended}.` } : null;
    case "grace": {
      const until = plan.restricts_at ? formatDay(plan.restricts_at) : null;
      return {
        tone: "info",
        text: `The period you paid for ended${ended ? ` on ${ended}` : ""}. Nothing has changed for you or your viewers${until ? `, and your plan keeps working until ${until}` : ""}. After that, nothing new can be added until a payment is recorded. Everything you already have stays, and your viewers can keep watching.`,
      };
    }
    case "restricted":
      return {
        tone: "error",
        text: `The period you paid for ended${ended ? ` on ${ended}` : ""}, so nothing new can be added until a payment is recorded. Everything you already have stays, and your viewers can keep watching.`,
      };
    default:
      return null;
  }
}

const METRIC: Record<string, string> = { storage_bytes: "Storage", videos: "Videos", watch_seconds: "Watch time" };

function amount(metric: string, value: number): string {
  if (metric === "storage_bytes") return formatBytes(value);
  if (metric === "watch_seconds") return formatDuration(value);
  return String(value);
}

/** One sentence for an alert, with the consequence, which differs by what ran out. */
export function alertText(alert: Pick<Alert, "metric" | "level" | "used" | "limit" | "percent">): string {
  const label = METRIC[alert.metric] ?? alert.metric;
  const figures = `${amount(alert.metric, alert.used)} of ${amount(alert.metric, alert.limit)}`;
  if (alert.level === "warning") return `${label}: ${figures} (${alert.percent}%). You are close to what your plan includes.`;
  if (alert.metric === "watch_seconds") {
    return `${label}: ${figures} (${alert.percent}%). This is over what your plan includes. Nothing stops anyone watching.`;
  }
  return `${label}: ${figures} (${alert.percent}%). This is full, so new uploads are refused until you are back under.`;
}
