"use client";

import Link from "next/link";
import { useEffect, useState } from "react";

import { api, type ApiFailure, type Schemas } from "@/lib/api/client";
import { useSession } from "@/lib/session";

import { button, Empty, ErrorNotice, main, surface } from "./controls";

export function CourseList() {
  const { session } = useSession();
  const allowed = session.status === "signed-in" && session.user.role === "creator";
  const [courses, setCourses] = useState<Schemas["CourseResponse"][]>([]);
  const [cursor, setCursor] = useState<string>();
  const [next, setNext] = useState<string | null>();
  const [error, setError] = useState<ApiFailure>();
  const [retry, setRetry] = useState(0);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    if (!allowed) return;
    let active = true;
    void api.courses.list(cursor).then((response) => {
      if (!active) return;
      if (response.ok) {
        setCourses((current) => cursor ? [...current, ...response.data.courses] : response.data.courses);
        setNext(response.data.next_cursor ?? null);
      } else {
        setError(response.error);
      }
      setLoading(false);
    });
    return () => { active = false; };
  }, [allowed, cursor, retry]);

  return <main id="main" className={main}>
    <h1 className="text-4xl font-medium tracking-tight">Courses</h1>
    {!allowed ? <p className="mt-5 text-mute">Course analytics is available to creators.</p> : <>
      <p className="mt-2 text-mute">Open a course to review its performance and manage student access.</p>
      <div className="mt-8 space-y-4">
        {error && <ErrorNotice message={error.message} retry={() => { setLoading(true); setError(undefined); setRetry((n) => n + 1); }} />}
        {loading && <p className="text-sm text-mute" role="status">Loading courses…</p>}
        {!loading && !error && courses.length === 0 && <Empty>Your courses will appear here.</Empty>}
        {courses.length > 0 && <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {courses.map((course) => <li key={course.id}>
            <Link href={`/courses/${course.id}`} className={`${surface} group flex h-full items-start justify-between gap-4 p-5 transition-colors hover:border-silver-lo`}>
              <div className="min-w-0">
                <h2 className="break-words text-lg font-medium">{course.title}</h2>
                <p className="mt-2 text-sm capitalize text-mute">{course.status}</p>
              </div>
              <span aria-hidden="true" className="text-mute group-hover:text-paper">↗</span>
            </Link>
          </li>)}
        </ul>}
        {next && !error && <button className={button} type="button" disabled={loading} onClick={() => { setLoading(true); setCursor(next); }}>Load more courses</button>}
      </div>
    </>}
  </main>;
}
