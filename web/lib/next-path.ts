/** Where to go after signing in. The API's Google sign-in uses the same default. */
export const AFTER_SIGN_IN = "/library";

/**
 * The page to return to after signing in, taken from `?next=`. Only a path on this site is
 * honoured: `//evil.example`, `/\evil.example`, `https://evil.example` and `javascript:` would all
 * turn a sign-in link into a redirect to somewhere else, so they fall back to the default. The API
 * checks the `next` of a Google sign-in by the same rules (`auth::google::service::safe_next`), so
 * both ways in land in the same place.
 */
export function safeNext(raw: string | string[] | undefined | null): string {
  const value = Array.isArray(raw) ? raw[0] : raw;
  // 512 bytes of UTF-8, as the API counts.
  if (!value || value.length > 512 || new TextEncoder().encode(value).length > 512) return AFTER_SIGN_IN;
  if (!value.startsWith("/") || value.startsWith("//") || value.includes("\\")) return AFTER_SIGN_IN;
  // Whitespace and control characters (a newline, a tab) are stripped by some browsers and can undo
  // the checks above.
  if (/[\s\u0000-\u001f\u007f-\u009f]/.test(value)) return AFTER_SIGN_IN;
  // The API's own addresses are not pages (it refuses anything under /v1 the same way).
  if (value.startsWith("/v1")) return AFTER_SIGN_IN;
  // Signing in again is pointless from a page that only exists to sign in.
  if (/^\/(login|register|forgot-password|verify-email|reset-password)(\/|\?|$)/.test(value)) return AFTER_SIGN_IN;
  return value;
}

/** The sign-in page, asked to come back to `here` afterwards (left out when that is the default). */
export function signInFor(here: string): string {
  const next = safeNext(here);
  return next === AFTER_SIGN_IN ? "/login" : `/login?${new URLSearchParams({ next })}`;
}
