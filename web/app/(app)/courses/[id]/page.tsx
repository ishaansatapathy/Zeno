import type { Metadata } from "next";

import { CourseDashboard } from "@/components/courses/CourseDashboard";

export const metadata: Metadata = { title: "Course analytics · Zeno" };

export default async function Page({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  return <CourseDashboard key={id} id={id} />;
}
