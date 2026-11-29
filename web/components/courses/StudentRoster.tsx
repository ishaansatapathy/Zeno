"use client";

import { useEffect, useRef, useState, type FormEvent } from "react";

import { api, type ApiFailure, type Schemas } from "@/lib/api/client";

import { button, Empty, ErrorNotice, input, surface } from "./controls";
import { count, istTime } from "./format";
import { StudentActionDialog, type StudentAction } from "./StudentActionDialog";

const REFRESH_MS = 30_000;
const cell = "min-w-0 px-4 py-2 align-top md:border-t md:border-line md:py-3.5";
const head = "bg-raise px-4 py-3 text-left text-xs font-medium text-mute";

type Filter = { q: string; watching: boolean; cursors: string[] };

export function StudentRoster({ course }: { course: string }) {
  const [filter, setFilter] = useState<Filter>({ q: "", watching: false, cursors: [] });
  const [search, setSearch] = useState("");
  const [page, setPage] = useState<Schemas["StudentsEnvelope"]>();
  const [error, setError] = useState<ApiFailure>();
  const [attempt, setAttempt] = useState(0);
  const [action, setAction] = useState<StudentAction>();
  const [notice, setNotice] = useState("");
  const [exporting, setExporting] = useState(false);
  const [exportError, setExportError] = useState<ApiFailure>();
  const heading = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let active = true;
    let busy = false;
    async function load() {
      if (busy) return;
      busy = true;
      const result = await api.courses.students(course, {
        q: filter.q || undefined, watching: filter.watching, cursor: filter.cursors.at(-1),
      });
      busy = false;
      if (!active) return;
      if (result.ok) {
        setPage(result.data);
        setError(undefined);
      } else {
        setError(result.error);
        if (result.error.status === 403 || result.error.status === 404) setPage(undefined);
      }
    }
    void load();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, REFRESH_MS);
    return () => { active = false; window.clearInterval(timer); };
  }, [course, filter, attempt]);

  function changeFilter(next: Filter) {
    setPage(undefined);
    setError(undefined);
    setExportError(undefined);
    setFilter(next);
  }

  function submitSearch(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    changeFilter({ ...filter, q: search.trim(), cursors: [] });
  }

  async function download() {
    setExportError(undefined);
    setExporting(true);
    const result = await api.courses.exportStudents(course, { q: filter.q || undefined, watching: filter.watching });
    setExporting(false);
    if (!result.ok) {
      setExportError(result.error);
      return;
    }
    const href = URL.createObjectURL(result.data);
    const link = document.createElement("a");
    link.href = href;
    link.download = "zeno-students.csv";
    document.body.append(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(href), 30_000);
  }

  function performed(message: string) {
    setAction(undefined);
    setNotice(message);
    heading.current?.focus({ preventScroll: true });
    if (filter.watching && filter.cursors.length > 0) changeFilter({ ...filter, cursors: [] });
    else setAttempt((n) => n + 1);
  }

  return <section id="students" aria-labelledby="students-heading" className="mt-10 scroll-mt-20">
    <div className="flex flex-wrap items-start justify-between gap-4">
      <div>
        <h2 id="students-heading" ref={heading} tabIndex={-1} className="text-2xl font-medium tracking-tight">Students</h2>
        <p className="mt-1 text-sm text-mute">Review progress and manage course access. Sharing scores flag activity for review.</p>
      </div>
      <button className={button} type="button" disabled={exporting || !page} onClick={() => void download()}>{exporting ? "Exporting…" : "Export CSV"}</button>
    </div>

    <div className="mt-5 flex flex-wrap gap-3">
      <form role="search" aria-label="Student roster" className="flex w-full max-w-md gap-2" onSubmit={submitSearch}>
        <input className={input} type="search" aria-label="Search students" placeholder="Name, email or phone" value={search} maxLength={120} onChange={(event) => setSearch(event.target.value)} />
        <button type="submit" className={button}>Search</button>
      </form>
      <button type="button" className={`${button} ${filter.watching ? "border-[#9cdcc9]/60 bg-[#9cdcc9]/10" : ""}`}
        aria-pressed={filter.watching}
        onClick={() => changeFilter({ ...filter, watching: !filter.watching, cursors: [] })}>
        <span aria-hidden="true" className="mr-2 inline-block h-2 w-2 rounded-full bg-[#9cdcc9]" />
        Watching now{page ? ` · ${count(page.watching_now)}` : ""}
      </button>
    </div>

    {notice && <p className="mt-3 text-sm text-[#9cdcc9]" role="status">{notice}</p>}
    <div className="mt-4 space-y-3">
      {exportError && <ErrorNotice message={exportError.message} />}
      {error && <ErrorNotice message={error.message} retry={() => { setError(undefined); setAttempt((n) => n + 1); }} />}
      {!page && !error && <p className="text-sm text-mute" role="status">Loading students…</p>}
      {page && page.students.length === 0 && <Empty>{filter.q ? "No students match this search." : filter.watching ? "No enrolled students are watching right now." : "This course has no enrollments yet."}</Empty>}
      {page && page.students.length > 0 && <div className={`${surface} min-w-0 overflow-x-auto`} tabIndex={0} role="region" aria-label="Student access and progress">
        <table role="table" className="block w-full text-sm md:table">
          <thead role="rowgroup" className="sr-only md:not-sr-only md:table-header-group"><tr role="row">
            <th scope="col" className={head}>Student</th><th scope="col" className={head}>Access</th>
            <th scope="col" className={head}>Progress</th><th scope="col" className={head}>Last seen (IST)</th>
            <th scope="col" className={head}>Active devices</th><th scope="col" className={head}>Sharing signals</th><th scope="col" className={head}>Actions</th>
          </tr></thead>
          <tbody role="rowgroup" className="block md:table-row-group">{page.students.map((student) => <StudentRow key={student.enrollment.id} student={student} total={page.lesson_count} act={(kind) => {
            setNotice("");
            setAction({ kind, student });
          }} />)}</tbody>
        </table>
      </div>}
      {(filter.cursors.length > 0 || page?.next_cursor) && <nav className="flex flex-wrap items-center justify-end gap-2" aria-label="Student pages">
        <button type="button" className={button} disabled={filter.cursors.length === 0 || !page}
          onClick={() => changeFilter({ ...filter, cursors: filter.cursors.slice(0, -1) })}>Previous</button>
        <span className="px-1 text-sm tabular-nums text-mute">Page {count(filter.cursors.length + 1)}</span>
        <button type="button" className={button} disabled={!page?.next_cursor}
          onClick={() => { if (page?.next_cursor) changeFilter({ ...filter, cursors: [...filter.cursors, page.next_cursor] }); }}>Next</button>
      </nav>}
    </div>
    {action && <StudentActionDialog course={course} action={action} close={() => setAction(undefined)} completed={performed} />}
  </section>;
}

function StudentRow({ student, total, act }: {
  student: Schemas["StudentResponse"]; total: number; act: (kind: StudentAction["kind"]) => void;
}) {
  const { enrollment } = student;
  const status = enrollment.revoked_at ? "Revoked" : enrollment.active ? "Active" : "Expired";
  return <tr role="row" className="grid grid-cols-2 border-t border-line py-2 first:border-0 md:table-row md:border-0">
    <th scope="row" role="rowheader" className={`${cell} col-span-2 text-left font-medium md:min-w-36 md:max-w-72`}>
      <span className="block break-words">{student.name}</span>
      <span className="mt-0.5 block break-all text-xs font-normal text-mute">{student.email || student.phone}</span>
    </th>
    <td role="cell" className={`${cell} md:min-w-32`}>
      <MobileLabel>Access</MobileLabel>
      <span className={status === "Active" ? "text-[#9cdcc9]" : "text-mute"}>{status}</span>
      {enrollment.expires_at && status !== "Revoked" && <span className="mt-0.5 block text-xs text-mute">{istTime(enrollment.expires_at)}</span>}
    </td>
    <td role="cell" className={`${cell} tabular-nums md:min-w-28`}><MobileLabel>Progress</MobileLabel>{total > 0 ? `${count(student.lessons_completed)} / ${count(total)} lessons` : "—"}</td>
    <td role="cell" className={`${cell} text-mute md:min-w-32`}><MobileLabel>Last seen (IST)</MobileLabel>{student.last_seen_at ? istTime(student.last_seen_at) : "Never"}</td>
    <td role="cell" className={`${cell} tabular-nums`}><MobileLabel>Active devices</MobileLabel>{count(student.active_devices)}</td>
    <td role="cell" className={`${cell} tabular-nums ${student.risk_score >= 50 ? "text-amber-200" : "text-mute"}`}>
      <MobileLabel>Sharing signals</MobileLabel>
      {student.risk_score ? `${count(student.risk_score)} / 100` : "None observed"}
    </td>
    <td role="cell" className={`${cell} col-span-2 md:min-w-40`}>
      <div className="flex flex-wrap gap-1.5">
        {student.active_devices > 0 && <button type="button" className={button} onClick={() => act("end")} aria-label={`End sessions for ${student.name}`}>End sessions</button>}
        {!enrollment.revoked_at && enrollment.expires_at && <button type="button" className={button} onClick={() => act("extend")} aria-label={`Extend access for ${student.name}`}>Extend</button>}
        {!enrollment.revoked_at && <button type="button" className={`${button} !text-fault`} onClick={() => act("revoke")} aria-label={`Revoke access for ${student.name}`}>Revoke</button>}
        {enrollment.revoked_at && student.active_devices === 0 && <span className="text-mute">—</span>}
      </div>
    </td>
  </tr>;
}

function MobileLabel({ children }: { children: string }) {
  return <span aria-hidden="true" className="mb-1 block text-xs text-mute md:hidden">{children}</span>;
}
