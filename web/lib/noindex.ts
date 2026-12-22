import type { Metadata } from "next";

/** For pages that are nobody's business but the person on them: sign-in screens, the app, links. */
export const noindex: NonNullable<Metadata["robots"]> = { index: false, follow: false };
