import { describe, expect, it } from "vitest";

import nextConfig from "../next.config.mjs";

type Rule = { source: string; headers: { key: string; value: string }[] };

/** The rules whose source matches `path`, as Next would match them (only the shapes used here). */
function matching(rules: Rule[], path: string): Rule[] {
  return rules.filter((rule) => {
    if (rule.source === "/:path*") return true;
    if (rule.source.startsWith("/:path((?!v1")) return !/^\/v1(\/|$)/.test(path);
    const pattern = rule.source.replace(/:[a-z]+\*/g, ".*").replace(/:[a-z]+/g, "[^/]+");
    return new RegExp(`^${pattern}$`).test(path);
  });
}

/** The value a path ends up with for a header: the last matching rule wins, as in Next. */
function header(rules: Rule[], path: string, key: string): string | undefined {
  let value: string | undefined;
  for (const rule of matching(rules, path)) {
    const found = rule.headers.find((h) => h.key === key);
    if (found) value = found.value;
  }
  return value;
}

describe("response headers", () => {
  it("forbid framing on every path, and no later rule loosens it", async () => {
    const rules: Rule[] = await nextConfig.headers!();
    const everywhere = rules.find((rule) => rule.source === "/:path*");
    const value = (key: string) => everywhere?.headers.find((h) => h.key === key)?.value;
    expect(value("Content-Security-Policy")).toBe("frame-ancestors 'none'");
    expect(value("X-Frame-Options")).toBe("DENY");
    // Next applies every matching rule, and a later one wins for the same key.
    const others = rules.filter((rule) => rule !== everywhere).flatMap((rule) => rule.headers.map((h) => h.key));
    expect(others).not.toContain("Content-Security-Policy");
    expect(others).not.toContain("X-Frame-Options");
  });

  it("keep an emailed token out of every Referer and every cache", async () => {
    const rules: Rule[] = await nextConfig.headers!();
    for (const path of ["/verify-email/abc", "/reset-password/abc", "/invite/abc"]) {
      expect(header(rules, path, "Referrer-Policy"), path).toBe("no-referrer");
      expect(header(rules, path, "Cache-Control"), path).toBe("no-store");
    }
  });

  it("keep a share link out of the Referer and out of search results", async () => {
    const rules: Rule[] = await nextConfig.headers!();
    for (const path of ["/s/abcdefghijklmnopqrstuv", "/s/abcdefghijklmnopqrstuv/opengraph-image"]) {
      expect(header(rules, path, "Referrer-Policy"), path).toBe("no-referrer");
      expect(header(rules, path, "X-Robots-Tag"), path).toBe("noindex, nofollow");
    }
  });

  it("leave the API's own Referrer-Policy alone, and set one on every page", async () => {
    const rules: Rule[] = await nextConfig.headers!();
    for (const path of ["/v1/auth/google/callback", "/v1/auth/google/start", "/v1"]) {
      expect(header(rules, path, "Referrer-Policy"), path).toBeUndefined();
    }
    for (const path of ["/", "/login", "/library", "/v10", "/settings"]) {
      expect(header(rules, path, "Referrer-Policy"), path).toBe("strict-origin-when-cross-origin");
    }
  });
});

describe("the API behind /v1", () => {
  it("is forwarded from the page's own origin", async () => {
    const rewrites = await nextConfig.rewrites!();
    const list = Array.isArray(rewrites) ? rewrites : [...(rewrites.beforeFiles ?? []), ...(rewrites.afterFiles ?? []), ...(rewrites.fallback ?? [])];
    const api = (process.env.API_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "");
    expect(list).toContainEqual({ source: "/v1/:path*", destination: `${api}/v1/:path*` });
  });
});
