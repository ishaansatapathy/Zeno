import path from "node:path";
import { fileURLToPath } from "node:url";

// Where the API listens. The browser never sees this: it calls /v1 on the page's own origin, and
// this server forwards those calls. In production the edge routes /v1 to the API directly, and
// this file is not involved.
const api = (process.env.API_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "");

/** @type {import('next').NextConfig} */
const nextConfig = {
  poweredByHeader: false,
  // The container image is built with NEXT_OUTPUT=standalone: a server and only the files it needs
  // (deploy/docker/web.Dockerfile). Left off otherwise, so `next start` behaves as usual.
  output: process.env.NEXT_OUTPUT === "standalone" ? "standalone" : undefined,
  reactStrictMode: true,
  // The app lives in web/, with its own lockfile. Say so, rather than let Next guess from
  // whatever lockfiles happen to sit further up the disk.
  turbopack: { root: path.dirname(fileURLToPath(import.meta.url)) },

  async rewrites() {
    // The session cookies are set by the API and belong to the page's origin because of this, so
    // there is no CORS to configure and the API's origin check sees the page's own origin. Google
    // sends the browser back to /v1/auth/google/callback on this origin too, and the API's
    // redirects (303 with a Location) come back through unchanged.
    return [{ source: "/v1/:path*", destination: `${api}/v1/:path*` }];
  },

  async headers() {
    // No page may be put inside another site's frame (clickjacking). Nothing of ours embeds these
    // pages. The old header is for old browsers. deploy/scripts/smoke.sh checks both through the edge.
    const unframable = [
      { key: "Content-Security-Policy", value: "frame-ancestors 'none'" },
      { key: "X-Frame-Options", value: "DENY" },
      { key: "X-Content-Type-Options", value: "nosniff" },
    ];
    // A link in an email carries a one-time token in its path. Keep it out of the Referer of
    // anything the page loads or links to, and out of every cache.
    const private_ = [
      { key: "Referrer-Policy", value: "no-referrer" },
      { key: "Cache-Control", value: "no-store" },
    ];
    // A share link is a capability: whoever holds the address may watch. It is kept out of the
    // Referer of anything the page loads, and out of search results.
    const capability = [
      { key: "Referrer-Policy", value: "no-referrer" },
      { key: "X-Robots-Tag", value: "noindex, nofollow" },
    ];
    return [
      { source: "/:path*", headers: unframable },
      // Pages only: the API sets its own Referrer-Policy on what it answers (no-referrer on the
      // redirects that carry Google's one-time code), and that must not be weakened here.
      { source: "/:path((?!v1(?:/|$)).*)", headers: [{ key: "Referrer-Policy", value: "strict-origin-when-cross-origin" }] },
      { source: "/verify-email/:token", headers: private_ },
      { source: "/reset-password/:token", headers: private_ },
      { source: "/invite/:token", headers: private_ },
      { source: "/s/:code", headers: capability },
      { source: "/s/:code/:path*", headers: capability },
    ];
  },
};

export default nextConfig;
