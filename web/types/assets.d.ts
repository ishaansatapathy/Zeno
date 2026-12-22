// Types for static asset imports (`import art from "./x.svg"`). Next writes the same reference into
// next-env.d.ts, which is not committed, so typecheck in CI needs it here too.
/// <reference types="next/image-types/global" />
