import type { ApiFailure } from "@/lib/api/client";

/** "2 minutes", "1 hour": a wait, as a person would say it. Always rounds up, never promises early. */
export function waitFor(seconds: number | null): string {
  if (seconds === null || seconds <= 0) return "a little while";
  if (seconds < 60) return seconds === 1 ? "1 second" : `${Math.ceil(seconds)} seconds`;
  if (seconds < 3600) {
    const minutes = Math.ceil(seconds / 60);
    return minutes === 1 ? "1 minute" : `${minutes} minutes`;
  }
  const hours = Math.ceil(seconds / 3600);
  return hours === 1 ? "1 hour" : `${hours} hours`;
}

/**
 * What to tell someone when a request failed in a way no field explains. The server's own message
 * is used when it is already good; only the ones that need a number or a different voice are
 * rewritten.
 */
export function describeFailure(failure: ApiFailure): string {
  switch (failure.code) {
    case "network":
      return failure.message;
    case "too_many_requests":
      return `Too many attempts. Try again in ${waitFor(failure.retryAfter)}.`;
    case "unavailable":
      return "Zeno is busy right now. Try again in a moment.";
    case "internal_error":
      return "Something went wrong on our side. Try again in a moment.";
    case "invalid_credentials":
      return "That email and password don't match. Check them and try again.";
    default:
      return failure.message;
  }
}

/**
 * Why a Google sign-in came back without one. The API puts the code in the address
 * (`/login?error=…`, `/settings?google=…`; see `Refusal` in crates/api/src/auth/google/service.rs).
 * Anything else in that place is ignored, so a crafted link cannot put its own words on the page.
 */
const GOOGLE_REFUSALS: Record<string, string> = {
  google_cancelled: "Google sign-in was cancelled, so nothing changed.",
  google_expired: "That Google sign-in took too long, or was already used. Start it again.",
  google_failed: "Google didn't confirm the sign-in. Try again in a moment.",
  google_unverified:
    "Google hasn't verified the email address on that Google account, so it can't start a Zeno account. Verify it with Google, or sign up with an email and a password.",
  google_link_required:
    "An account already uses this email address. Sign in with its password, then connect Google in Settings.",
  account_restricted: "This account can't be signed in to right now.",
  google_in_use: "That Google account already signs in to a different Zeno account. Choose another Google account, or disconnect it from the other one first.",
  google_already_connected: "A Google account is already connected here. Disconnect it before connecting another.",
  google_unavailable: "Signing in with Google isn't switched on here.",
  too_many_attempts: "Too many sign-in attempts. Wait a few minutes and try again.",
};

export function googleRefusal(code: string | string[] | undefined | null): string | null {
  const value = Array.isArray(code) ? code[0] : code;
  return value && Object.hasOwn(GOOGLE_REFUSALS, value) ? (GOOGLE_REFUSALS[value] ?? null) : null;
}

/** Every code the page knows, for the test that keeps this list and the API's in step. */
export const GOOGLE_REFUSAL_CODES = Object.keys(GOOGLE_REFUSALS);
