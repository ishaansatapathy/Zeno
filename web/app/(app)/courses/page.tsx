import type { Metadata } from "next";

import { CourseList } from "@/components/courses/CourseList";

export const metadata: Metadata = { title: "Courses · Zeno" };

export default function Page() {
  return <CourseList />;
}
