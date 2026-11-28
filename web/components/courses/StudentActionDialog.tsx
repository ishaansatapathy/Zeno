"use client";

import { useEffect, useRef, useState, type FormEvent } from "react";

import { api, type ApiFailure, type Schemas } from "@/lib/api/client";

import { button, ErrorNotice, input, primary } from "./controls";
import { count, istDate, istTime } from "./format";

export type StudentAction = { kind: "revoke" | "extend" | "end"; student: Schemas["StudentResponse"] };

const label = { revoke: "Revoke access", extend: "Extend access", end: "End sessions" };

export function StudentActionDialog({ course, action, close, completed }: {
  course: string; action: StudentAction; close: () => void; completed: (message: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const [value, setValue] = useState("");
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<ApiFailure>();
  const { kind, student } = action;
  const expiry = student.enrollment.expires_at;

  useEffect(() => {
    dialog.current?.showModal();
    cancel.current?.focus();
  }, []);

  function dismiss() {
    dialog.current?.close();
    close();
  }

  async function confirm(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending) return;
    setPending(true);
    setFailure(undefined);
    const user = student.enrollment.user_id;
    if (kind === "end") {
      const result = await api.courses.endSessions(course, user);
      if (result.ok) {
        dialog.current?.close();
        const { ended } = result.data;
        completed(ended ? `Ended ${count(ended)} playback ${ended === 1 ? "session" : "sessions"} for ${student.name}.` : `${student.name} has no open playback sessions.`);
      } else {
        setFailure(result.error);
      }
    } else {
      const result = kind === "revoke"
        ? await api.courses.revoke(course, user, value.trim() || undefined)
        : await api.courses.extend(course, user, `${value}T23:59:59.999+05:30`);
      if (result.ok) {
        dialog.current?.close();
        completed(kind === "revoke" ? `Revoked course access for ${student.name}.` : `Extended course access for ${student.name}.`);
      } else {
        setFailure(result.error);
      }
    }
    setPending(false);
  }

  return <dialog ref={dialog} aria-labelledby="student-action-title" aria-describedby="student-action-note"
    className="w-[calc(100%_-_2rem)] max-w-md rounded-xl border border-line-hi bg-panel p-0 text-paper backdrop:bg-black/75"
    onCancel={(event) => { event.preventDefault(); if (!pending) dismiss(); }}>
    <form className="space-y-4 p-5 sm:p-6" onSubmit={(event) => void confirm(event)}>
      <div>
        <h3 id="student-action-title" className="text-xl font-medium">{label[kind]}</h3>
        <p id="student-action-note" className="mt-2 break-words text-sm text-mute">
          {kind === "end" && `End ${student.name}’s viewing sessions for this course. They can play again while they have access.`}
          {kind === "revoke" && `Remove ${student.name}’s enrollment access for this course.`}
          {kind === "extend" && (expiry ? `${student.name}’s current expiration is ${istTime(expiry)} IST.` : `Extend the expiration for ${student.name}.`)}
        </p>
      </div>
      {kind === "revoke" && <label className="block text-sm">Reason (optional)
        <input className={`${input} mt-1`} type="text" maxLength={300} value={value} disabled={pending} onChange={(event) => setValue(event.target.value)} />
      </label>}
      {kind === "extend" && <label className="block text-sm">Access through (IST)
        <input className={`${input} mt-1`} type="date" min={istDate()} required value={value} disabled={pending} onChange={(event) => setValue(event.target.value)} />
      </label>}
      {failure && <ErrorNotice message={failure.fields.expires_at ?? failure.fields.reason ?? failure.message} />}
      <div className="flex flex-wrap justify-end gap-2">
        <button className={button} type="button" ref={cancel} disabled={pending} onClick={dismiss}>Cancel</button>
        <button className={primary} type="submit" disabled={pending}>{pending ? "Saving…" : label[kind]}</button>
      </div>
    </form>
  </dialog>;
}
