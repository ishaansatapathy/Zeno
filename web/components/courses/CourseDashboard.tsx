"use client";

import Link from "next/link";
import { lazy, Suspense, useEffect, useState, type FormEvent } from "react";

import { api, type Result, type Schemas } from "@/lib/api/client";
import { useSession } from "@/lib/session";

import { button, ErrorNotice, input, main, surface } from "./controls";
import { count, duration, istDate, istTime, money } from "./format";
import { StudentRoster } from "./StudentRoster";

const Charts = lazy(() => import("./Charts"));

export function CourseDashboard({ id }: { id: string }) {
  const { session } = useSession();
  const allowed = session.status === "signed-in" && session.user.role === "creator";
  const [course, setCourse] = useState<Result<Schemas["CourseEnvelope"]>>();
  const [report, setReport] = useState<Result<Schemas["CourseAnalytics"]>>();
  const [courseAttempt, setCourseAttempt] = useState(0);
  const [reportAttempt, setReportAttempt] = useState(0);
  const [range, setRange] = useState(() => ({ from: istDate(29), to: istDate() }));
  const [form, setForm] = useState(range);
  const canRead = allowed && course?.ok === true;

  useEffect(() => {
    if (!allowed) return;
    let active = true;
    void api.courses.get(id).then((result) => { if (active) setCourse(result); });
    return () => { active = false; };
  }, [allowed, id, courseAttempt]);

  useEffect(() => {
    if (!canRead) return;
    let active = true;
    void api.courses.analytics(id, range).then((result) => { if (active) setReport(result); });
    return () => { active = false; };
  }, [canRead, id, range, reportAttempt]);

  function apply(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (range.from === form.from && range.to === form.to) return;
    setReport(undefined);
    setRange(form);
  }

  return <main id="main" className={main}>
    <Link href="/courses" className="inline-flex items-center gap-2 text-sm text-mute hover:text-paper"><span aria-hidden="true">←</span> Courses</Link>
    {!allowed && <p className="mt-5 text-mute">Course analytics is available to creators.</p>}
    {allowed && !course && <p className="mt-5 text-sm text-mute" role="status">Loading course…</p>}
    {allowed && course?.ok === false && <div className="mt-5">
      <ErrorNotice message={course.error.message} retry={course.error.status === 404 ? undefined : () => { setCourse(undefined); setCourseAttempt((n) => n + 1); }} />
    </div>}
    {allowed && course?.ok && <>
      <div className="mt-5 flex flex-wrap items-end justify-between gap-4 border-b border-line-hi pb-6">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-3">
            <h1 className="break-words text-3xl font-medium tracking-tight sm:text-5xl">{course.data.course.title}</h1>
            <span className="rounded-full border border-line-hi px-2.5 py-1 text-xs capitalize text-mute">{course.data.course.status}</span>
          </div>
          <p className="mt-2 text-sm text-mute">Course analytics</p>
        </div>
        <a className={button} href="#students">Manage students <span className="ml-2" aria-hidden="true">↓</span></a>
      </div>

      <section aria-labelledby="overview-heading" className="mt-7">
        <div className="mb-5 flex flex-wrap items-end justify-between gap-4">
          <div>
            <h2 id="overview-heading" className="text-xl font-medium">Overview</h2>
            {report?.ok && <p className="mt-1 text-sm text-mute">{report.data.refreshed_at ? `Updated ${istTime(report.data.refreshed_at)} IST` : "Waiting for the first analytics refresh."}</p>}
          </div>
          <form className="flex w-full flex-wrap items-end gap-2 sm:w-auto" onSubmit={apply}>
            <label className="min-w-0 flex-1 text-xs text-mute sm:flex-none">From (IST)
              <input type="date" className={`${input} mt-1 block`} required min={istDate(89)} max={form.to || istDate()} value={form.from} onChange={(event) => setForm({ ...form, from: event.target.value })} />
            </label>
            <label className="min-w-0 flex-1 text-xs text-mute sm:flex-none">To (IST)
              <input type="date" className={`${input} mt-1 block`} required min={form.from || istDate(89)} max={istDate()} value={form.to} onChange={(event) => setForm({ ...form, to: event.target.value })} />
            </label>
            <button className={button} type="submit">Apply</button>
          </form>
        </div>
        {!report && <p className="text-sm text-mute" role="status">Loading analytics…</p>}
        {report?.ok === false && <ErrorNotice message={report.error.message} retry={() => { setReport(undefined); setReportAttempt((n) => n + 1); }} />}
        {report?.ok && <>
          <Overview totals={report.data.totals} />
          <Suspense fallback={<p className="mt-4 text-sm text-mute" role="status">Loading charts…</p>}>
            <Charts report={report.data} />
          </Suspense>
        </>}
      </section>
      <StudentRoster course={id} />
    </>}
  </main>;
}

function Overview({ totals }: { totals: Schemas["AnalyticsTotals"] }) {
  const metrics = [
    { label: "Net revenue", value: money(totals.net_revenue_paise), detail: `${money(totals.refunded_paise)} refunded` },
    { label: "Enrollments", value: count(totals.enrollments), detail: `${count(totals.refunds)} refunds` },
    { label: "Watch time", value: duration(totals.watch_seconds), detail: `${count(totals.completions)} lesson completions` },
    { label: "Unique viewers", value: count(totals.unique_viewers), detail: `${count(totals.views)} playback starts` },
  ];
  return <dl className="grid grid-cols-2 gap-3 lg:grid-cols-4">
    {metrics.map((metric) => <div key={metric.label} className={`${surface} min-w-0 p-3.5 sm:p-5`}>
      <dt className="text-sm text-mute">{metric.label}</dt>
      <dd className="mt-2 break-words text-xl font-medium tabular-nums tracking-tight sm:text-3xl">{metric.value}</dd>
      <dd className="mt-2 text-xs text-mute sm:text-sm">{metric.detail}</dd>
    </div>)}
  </dl>;
}
