import type { Schemas } from "@/lib/api/client";

export type AccountRole = Schemas["Role"];

export interface NavItem {
  href: string;
  label: string;
}

const LIBRARY = { href: "/library", label: "Library" };
const STUDIO = { href: "/studio", label: "Studio" };
const LIVE = { href: "/live", label: "Live" };
const MEETINGS = { href: "/meetings", label: "Meetings" };
const COURSES = { href: "/courses", label: "Courses" };
const TEAM = { href: "/team", label: "Team" };
const ADMIN = { href: "/admin", label: "Admin" };

/**
 * The app's sections, as a role sees them. Everyone has a library, meetings and teams; making
 * things to sell or stream is for creators (and admins, who can do what a creator does); the
 * console is for staff. The API decides what each may do; this only leaves out what would be
 * refused anyway.
 */
export function navFor(role: AccountRole): NavItem[] {
  switch (role) {
    case "creator":
      return [LIBRARY, STUDIO, LIVE, MEETINGS, COURSES, TEAM];
    case "admin":
      return [LIBRARY, STUDIO, LIVE, MEETINGS, COURSES, TEAM, ADMIN];
    case "support":
      return [LIBRARY, MEETINGS, TEAM, ADMIN];
    case "student":
      return [LIBRARY, MEETINGS, TEAM];
  }
}

/** Whether a link is the section the page is in: the page itself, or anything under it. */
export function isCurrent(href: string, pathname: string): boolean {
  return pathname === href || pathname.startsWith(`${href}/`);
}

/** Up to two letters for an account's badge: the first of the first and last names. */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean);
  const first = words[0] ? [...words[0]][0] : undefined;
  const last = words.length > 1 ? [...(words[words.length - 1] ?? "")][0] : undefined;
  return ((first ?? "") + (last ?? "")).toLocaleUpperCase() || "?";
}
