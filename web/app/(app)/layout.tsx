import type { Metadata } from "next";
import type { ReactNode } from "react";

import { AppFrame } from "@/components/app/AppFrame";
import { stroke } from "@/lib/sketch";
import { noindex } from "@/lib/noindex";
import { SessionProvider } from "@/lib/session";

export const metadata: Metadata = { robots: noindex };

/** Everything behind a sign-in. */
export default function AppLayout({ children }: { children: ReactNode }) {
  // The pencil line under the bar is drawn here, on the server, like every other drawing.
  const rule = stroke(
    [
      [0, 4.5],
      [300, 5.5],
      [700, 3.5],
      [1200, 5],
    ],
    23,
    2,
  );
  return (
    <SessionProvider>
      <AppFrame rule={rule}>{children}</AppFrame>
    </SessionProvider>
  );
}
