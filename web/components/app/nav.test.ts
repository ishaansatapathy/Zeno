import { describe, expect, it } from "vitest";

import { initials, isCurrent, navFor } from "./nav";

describe("navFor", () => {
  it("gives everyone a library, meetings and teams", () => {
    for (const role of ["student", "creator", "admin", "support"] as const) {
      const hrefs = navFor(role).map((item) => item.href);
      expect(hrefs).toContain("/library");
      expect(hrefs).toContain("/meetings");
      expect(hrefs).toContain("/team");
    }
  });

  it("keeps making and selling for creators and admins, and the console for staff", () => {
    const of = (role: Parameters<typeof navFor>[0]) => navFor(role).map((item) => item.href);
    expect(of("student")).not.toContain("/studio");
    expect(of("student")).not.toContain("/courses");
    expect(of("student")).not.toContain("/admin");
    expect(of("creator")).toEqual(expect.arrayContaining(["/studio", "/live", "/courses"]));
    expect(of("creator")).not.toContain("/admin");
    expect(of("support")).toContain("/admin");
    expect(of("support")).not.toContain("/courses");
    expect(of("admin")).toEqual(expect.arrayContaining(["/studio", "/live", "/courses", "/admin"]));
  });
});

describe("isCurrent", () => {
  it("matches the section and what is under it, not a section that merely starts the same", () => {
    expect(isCurrent("/library", "/library")).toBe(true);
    expect(isCurrent("/library", "/library/abc")).toBe(true);
    expect(isCurrent("/team", "/teams")).toBe(false);
    expect(isCurrent("/live", "/library")).toBe(false);
  });
});

describe("initials", () => {
  it("takes the first letter of the first and last names", () => {
    expect(initials("Asha Rao")).toBe("AR");
    expect(initials("  maria  de la  cruz ")).toBe("MC");
    expect(initials("Ishaan")).toBe("I");
  });

  it("copes with letters outside the basic plane and with nothing at all", () => {
    expect(initials("𝒜da Lovelace")).toBe("𝒜L");
    expect(initials("   ")).toBe("?");
    expect(initials("élodie")).toBe("É");
  });
});
