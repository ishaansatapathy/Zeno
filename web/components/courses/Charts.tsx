"use client";

import { useState, type PointerEvent } from "react";

import type { Schemas } from "@/lib/api/client";

import { input, surface } from "./controls";
import { count, duration, money, shortDate } from "./format";

const width = 600;
const height = 144;
const accent = "#9cdcc9";
const header = "px-3 py-2 text-left font-medium";
const cell = "border-t border-line-hi px-3 py-2 tabular-nums";

function indexFromPointer(event: PointerEvent<SVGSVGElement>, length: number) {
  const bounds = event.currentTarget.getBoundingClientRect();
  return Math.max(0, Math.min(length - 1, Math.floor((event.clientX - bounds.left) / bounds.width * length)));
}

export default function Charts({ report }: { report: Schemas["CourseAnalytics"] }) {
  return <div className="mt-4 grid items-start gap-4 lg:grid-cols-2">
    <Finance daily={report.daily} />
    <Retention lessons={report.lessons} />
  </div>;
}

function Finance({ daily }: { daily: Schemas["FinanceDay"][] }) {
  const [series, setSeries] = useState<"revenue_paise" | "enrollments">("revenue_paise");
  const [point, setPoint] = useState<number>();
  const max = Math.max(1, ...daily.map((day) => day[series]));
  const selected = point === undefined ? undefined : daily[point];
  const format = series === "revenue_paise" ? money : count;
  const slot = width / Math.max(daily.length, 1);
  return <section aria-labelledby="finance-heading" className={`${surface} min-w-0 p-4 sm:p-5`}>
    <div className="flex flex-wrap items-center justify-between gap-3">
      <h3 id="finance-heading" className="text-lg font-medium">Daily activity</h3>
      <select aria-label="Daily metric" className={`${input} w-auto`} value={series} onChange={(event) => setSeries(event.target.value === "enrollments" ? "enrollments" : "revenue_paise")}>
        <option value="revenue_paise">Gross revenue</option><option value="enrollments">Enrollments</option>
      </select>
    </div>
    <div className="mt-4 space-y-2">
      <p className="min-h-5 text-sm text-mute">{selected ? `${shortDate(selected.day)} · ${format(selected[series])}` : `Daily peak · ${format(Math.max(0, ...daily.map((day) => day[series])))}`}</p>
      <svg aria-hidden="true" viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" className="h-32 w-full sm:h-36" onPointerLeave={() => setPoint(undefined)} onPointerMove={(event) => setPoint(indexFromPointer(event, daily.length))}>
        <Grid />
        {daily.map((day, index) => {
          const bar = day[series] / max * (height - 5);
          const gap = Math.min(4, slot / 4);
          return <rect key={day.day} x={index * slot + gap} y={height - bar} width={slot - gap * 2} height={bar} rx={Math.min(2, slot / 5)} fill={accent} opacity={point === undefined || point === index ? 0.92 : 0.45} />;
        })}
      </svg>
      {daily.length > 0 && <div aria-hidden="true" className="flex justify-between text-xs text-mute"><span>{shortDate(daily[0].day)}</span><span>{shortDate(daily[daily.length - 1].day)}</span></div>}
    </div>
    <details className="mt-4 border-t border-line-hi pt-3">
      <summary className="cursor-pointer text-sm text-paper">Daily activity data</summary>
      <div className="mt-2 max-h-72 overflow-auto" tabIndex={0} role="region" aria-label="Daily activity values">
        <table className="w-full text-sm">
          <thead><tr><th scope="col" className={header}>IST date</th><th scope="col" className={header}>Gross</th><th scope="col" className={header}>Refunded</th><th scope="col" className={header}>Enrollments</th></tr></thead>
          <tbody>{daily.map((day) => <tr key={day.day}><th scope="row" className={`${cell} whitespace-nowrap text-left font-normal`}>{shortDate(day.day)}</th><td className={cell}>{money(day.revenue_paise)}</td><td className={cell}>{money(day.refunded_paise)}</td><td className={cell}>{count(day.enrollments)}</td></tr>)}</tbody>
        </table>
      </div>
    </details>
  </section>;
}

function Retention({ lessons }: { lessons: Schemas["LessonAnalytics"][] }) {
  const [selected, setSelected] = useState("");
  const [point, setPoint] = useState<number>();
  const lesson = lessons.find((item) => item.lesson_id === selected) ?? lessons[0];
  const max = Math.max(1, ...(lesson?.retention ?? []));
  const x = (index: number) => index / 99 * width;
  const y = (value: number) => height - 1 - value / max * (height - 12);
  const line = lesson?.retention.map((value, index) => `${x(index)},${y(value)}`).join(" ");
  const hasCoverage = lesson?.retention.some((value) => value > 0);
  return <section aria-labelledby="retention-heading" className={`${surface} min-w-0 p-4 sm:p-5`}>
    <div className="flex flex-wrap items-center justify-between gap-3">
      <h3 id="retention-heading" className="text-lg font-medium">Lesson retention</h3>
      {lesson && <select aria-label="Lesson" className={`${input} max-w-full sm:w-52`} value={lesson.lesson_id} onChange={(event) => { setSelected(event.target.value); setPoint(undefined); }}>
        {lessons.map((item) => <option key={item.lesson_id} value={item.lesson_id}>{item.title}{item.deleted ? " (deleted)" : ""}</option>)}
      </select>}
    </div>
    {!lesson && <p className="py-14 text-sm text-mute">Lesson retention will appear after lessons are added.</p>}
    {lesson && <>
      <div className="mt-4 space-y-2">
        <p className="min-h-5 text-sm text-mute">{!hasCoverage ? "No measured watch time in this range." : point === undefined ? `${count(lesson.unique_viewers)} unique viewers · ${duration(lesson.watch_seconds)} watched` : `${point}% · ${count(lesson.retention[point])} viewers`}</p>
        <svg aria-hidden="true" viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" className="h-32 w-full sm:h-36" onPointerLeave={() => setPoint(undefined)} onPointerMove={(event) => setPoint(indexFromPointer(event, 100))}>
          <Grid />
          {hasCoverage && <>
            <polygon points={`0,${height} ${line} ${width},${height}`} fill={accent} fillOpacity={0.11} />
            <polyline points={line} fill="none" stroke={accent} strokeWidth={2} vectorEffect="non-scaling-stroke" />
            {point !== undefined && <line x1={x(point)} x2={x(point)} y1={0} y2={height} stroke={accent} strokeDasharray="4 4" vectorEffect="non-scaling-stroke" />}
          </>}
        </svg>
        <div aria-hidden="true" className="flex justify-between text-xs text-mute"><span>0%</span><span>Video position</span><span>100%</span></div>
      </div>
      {lesson.top_dropoffs.length > 0 && <p className="mt-3 text-sm text-mute">Largest drop-offs <span className="ml-1 text-paper">{lesson.top_dropoffs.map((drop) => drop.time_seconds == null ? `${drop.bucket}%` : duration(drop.time_seconds)).join(" · ")}</span></p>}
      <details className="mt-4 border-t border-line-hi pt-3">
        <summary className="cursor-pointer text-sm text-paper">Retention data</summary>
        <div className="mt-2 max-h-64 overflow-auto" tabIndex={0} role="region" aria-label="Lesson retention values">
          <table className="w-full text-sm">
            <thead><tr><th scope="col" className={header}>Video position</th><th scope="col" className={header}>Viewers</th></tr></thead>
            <tbody>{lesson.retention.map((value, index) => <tr key={index}><th scope="row" className={`${cell} text-left font-normal`}>{index}–{index + 1}%</th><td className={cell}>{count(value)}</td></tr>)}</tbody>
          </table>
        </div>
      </details>
    </>}
  </section>;
}

function Grid() {
  return <path d={`M 0 1 H ${width} M 0 48 H ${width} M 0 96 H ${width} M 0 143 H ${width}`} stroke="#313630" strokeWidth="1" vectorEffect="non-scaling-stroke" />;
}
