"use client";

import { useEffect, useRef, useState, type FormEvent } from "react";

import { button, ErrorNotice, input, primary } from "@/components/courses/controls";
import type { ApiFailure, Result } from "@/lib/api/client";

export type Confirmation = {
  title: string;
  description: string;
  run: (reason: string) => Promise<Result<unknown>>;
};

export function ReasonDialog({ action, close }: { action: Confirmation; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiFailure>();

  useEffect(() => {
    dialog.current?.showModal();
    cancel.current?.focus();
  }, []);

  function dismiss() {
    dialog.current?.close();
    close();
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || !reason.trim()) return;
    setBusy(true);
    setError(undefined);
    const result = await action.run(reason.trim());
    if (result.ok) dismiss();
    else {
      setError(result.error);
      setBusy(false);
    }
  }

  return <dialog ref={dialog}
    aria-labelledby="admin-action-title" aria-describedby="admin-action-description"
    className="w-[calc(100%_-_2rem)] max-w-md rounded-xl border border-line-hi bg-panel p-0 text-paper backdrop:bg-black/75"
    onCancel={(event) => { event.preventDefault(); if (!busy) dismiss(); }}>
    <form className="space-y-4 p-5 sm:p-6" onSubmit={(event) => void submit(event)}>
      <div>
        <h2 id="admin-action-title" className="text-xl font-medium">{action.title}</h2>
        <p id="admin-action-description" className="mt-2 break-words text-sm text-mute">{action.description}</p>
      </div>
      <label className="block text-sm">Reason
        <input className={`${input} mt-1`} required maxLength={300} disabled={busy}
          value={reason} onChange={(event) => setReason(event.target.value)} />
      </label>
      {error && <ErrorNotice message={error.fields.reason ?? error.message} />}
      <div className="flex flex-wrap justify-end gap-2">
        <button className={button} type="button" ref={cancel} disabled={busy} onClick={dismiss}>Cancel</button>
        <button className={primary} type="submit" disabled={busy || !reason.trim()}>{busy ? "Saving…" : action.title}</button>
      </div>
    </form>
  </dialog>;
}
