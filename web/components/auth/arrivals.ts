/** Notices that arrive with the page: the person was sent here by another screen. */
export const ARRIVALS = {
  reset: "Your password is updated. Sign in with the new one.",
  expired: "Your session ended. Sign in to continue.",
  "signed-out": "You're signed out.",
  "password-changed": "Your password is changed, and you're signed out everywhere. Sign in with the new one.",
  deleted: "Your account is deleted. Thank you for trying Zeno.",
} as const;

export type Arrival = keyof typeof ARRIVALS;

/** The notice named by `?arrival=`, if it names one; anything else in the address is ignored. */
export function arrivalOf(raw: string | string[] | undefined): Arrival | null {
  const value = Array.isArray(raw) ? raw[0] : raw;
  return value && Object.hasOwn(ARRIVALS, value) ? (value as Arrival) : null;
}
