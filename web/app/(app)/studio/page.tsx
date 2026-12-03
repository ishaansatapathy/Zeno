import type { Metadata } from "next";

import { Studio } from "@/components/studio/Studio";

export const metadata: Metadata = { title: "Studio | Zeno" };

export default function StudioPage() {
  return <Studio />;
}
