import "./globals.css";

import type { Metadata, Viewport } from "next";
import localFont from "next/font/local";
import type { ReactNode } from "react";

// next/font reads these paths at build time, so they have to be plain strings. Both families are
// under the SIL Open Font License, and both files are preloaded on every page, so only what is used
// is listed: upright only, Latin only.
//
// Shantell Sans letters the headings. This file has the weight axis and the "bounce" axis (BNCE),
// which the hero's headline uses to settle its letters as they arrive.
const shantell = localFont({
  src: [{ path: "../node_modules/@fontsource-variable/shantell-sans/files/shantell-sans-latin-bnce-normal.woff2", weight: "300 800", style: "normal" }],
  variable: "--font-shantell",
  display: "swap",
});

// Atkinson Hyperlegible Next sets everything that is read for longer than a heading.
const atkinson = localFont({
  src: [
    { path: "../node_modules/@fontsource-variable/atkinson-hyperlegible-next/files/atkinson-hyperlegible-next-latin-wght-normal.woff2", weight: "200 800", style: "normal" },
  ],
  variable: "--font-atkinson",
  display: "swap",
});

// Link previews need absolute addresses. Where the site lives is SITE_URL (the same address the
// API calls CLIENT_URL); without it, a preview would point at localhost.
const siteUrl = process.env.SITE_URL ?? "http://localhost:3000";

export const metadata: Metadata = {
  metadataBase: new URL(siteUrl),
  title: "Zeno: record it once, the link is ready when you stop",
  description:
    "Record your screen, camera and voice in the browser. It uploads while you talk, the link is on your clipboard when you stop, and anyone can watch without an account.",
};

export const viewport: Viewport = { themeColor: "#eceae4", colorScheme: "light" };

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en" className={`${shantell.variable} ${atkinson.variable}`}>
      <body>
        <a href="#main" className="skip">
          Skip to content
        </a>
        {children}
      </body>
    </html>
  );
}
