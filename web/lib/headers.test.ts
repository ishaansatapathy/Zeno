import { describe, expect, it } from "vitest";

import nextConfig from "../next.config.mjs";

type Rule = { source: string; headers: { key: string; value: string }[] };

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
});
