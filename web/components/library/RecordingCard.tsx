"use client";

import Link from "next/link";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { Dialog, Tag, ui } from "@/components/app/ui";
import { Notice, Submit, TextField, focusField } from "@/components/forms/controls";
import { limits } from "@/lib/api/limits";

import { copyLink, remove, rename, toggleComments } from "./actions";
import s from "./library.module.css";
import { clock, sourceName, statusName, visibilityName, type Recording } from "./rows";

const day = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

/** The colour a recording's still takes, by what made it. */
export const SOURCE_TONE: Record<string, string> = {
  extension: "sky",
  studio: "lilac",
  stream: "blush",
  meeting: "sage",
  upload: "butter",
};

export function statusTone(status: string): "sage" | "blush" | "butter" {
  return status === "ready" ? "sage" : status === "failed" ? "blush" : "butter";
}

/** The still at the top of a card: the recording's colour, a play mark, and how long it is. */
export function Still({ recording }: { recording: Pick<Recording, "source" | "status" | "duration_seconds"> }) {
  const ready = recording.status === "ready";
  return (
    <div className={s.still} data-tone={SOURCE_TONE[recording.source] ?? "sky"} aria-hidden="true">
      {ready ? (
        <svg viewBox="0 0 48 48" className={s.play} focusable="false">
          <circle cx="24" cy="24" r="21" />
          <path d="M19.5 15.5 33.5 24 19.5 32.5Z" />
        </svg>
      ) : (
        <span className={s.stillState}>{statusName(recording.status)}</span>
      )}
      {ready && recording.duration_seconds ? <span className={s.length}>{clock(recording.duration_seconds)}</span> : null}
    </div>
  );
}

/**
 * One recording in the library: what it is, and the things done to it most: copy its link, rename
 * it, turn comments on or off, delete it. Everything else is on its own page.
 */
export function RecordingCard({
  recording,
  onChange,
  onRemove,
  say,
}: {
  recording: Recording;
  onChange: (recording: Recording) => void;
  onRemove: (id: string) => void;
  say: (text: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [dialog, setDialog] = useState<"rename" | "delete" | null>(null);
  const [manual, setManual] = useState<string | null>(null);
  const ready = recording.status === "ready";

  async function copy() {
    if (busy) return;
    setBusy(true);
    const result = await copyLink(recording);
    setBusy(false);
    if (result.ok) {
      if (result.recording) onChange(result.recording);
      setManual(null);
      return say("Link copied.");
    }
    if (result.url) setManual(result.url);
    say(result.message);
  }

  async function comments() {
    if (busy) return;
    setBusy(true);
    const result = await toggleComments(recording);
    setBusy(false);
    if (result.recording) onChange(result.recording);
    say(result.message);
  }

  return (
    <li className={s.card}>
      <Link href={`/library/${recording.id}`} className={s.cardLink} aria-label={`Open ${recording.title}`}>
        <Still recording={recording} />
      </Link>
      <div className={s.cardBody}>
        <h2 className={s.cardTitle}>
          <Link href={`/library/${recording.id}`}>{recording.title}</Link>
        </h2>
        <p className={s.meta}>
          {sourceName(recording.source)}, {day.format(new Date(recording.created_at))}
        </p>
        <div className={s.tags}>
          {/* The still shows the state in large type; it is hidden from screen readers, so say it here. */}
          {!ready ? <span className="visually-hidden">{statusName(recording.status)}.</span> : null}
          <Tag>{visibilityName(recording.visibility)}</Tag>
          <Tag>
            {recording.view_count.toLocaleString()} {recording.view_count === 1 ? "view" : "views"}
          </Tag>
        </div>
        {manual ? (
          <label className={s.manual}>
            <span className="visually-hidden">Link to {recording.title}</span>
            <input readOnly value={manual} onFocus={(event) => event.currentTarget.select()} autoFocus />
          </label>
        ) : null}
        <div className={s.cardActions}>
          <button type="button" className={ui.quiet} onClick={() => void copy()} disabled={busy} aria-label={`Copy a link to ${recording.title}`}>
            {busy ? "One moment…" : "Copy link"}
          </button>
          <MoreMenu label={`More for ${recording.title}`}>
            {(close) => (
              <>
                <button
                  type="button"
                  onClick={() => {
                    close();
                    setDialog("rename");
                  }}
                >
                  Rename
                </button>
                <button
                  type="button"
                  onClick={() => {
                    close();
                    void comments();
                  }}
                  disabled={busy}
                  aria-pressed={recording.comments_enabled}
                >
                  {recording.comments_enabled ? "Turn comments off" : "Turn comments on"}
                </button>
                <Link href={`/library/${recording.id}#links`} onClick={close}>
                  Links and passwords
                </Link>
                <button
                  type="button"
                  className={s.dangerItem}
                  onClick={() => {
                    close();
                    setDialog("delete");
                  }}
                >
                  Delete
                </button>
              </>
            )}
          </MoreMenu>
        </div>
      </div>
      <Dialog open={dialog === "rename"} onClose={() => setDialog(null)} title="Rename">
        <RenameForm
          recording={recording}
          onDone={(fresh, message) => {
            if (fresh) onChange(fresh);
            if (message) say(message);
            setDialog(null);
          }}
        />
      </Dialog>
      <Dialog open={dialog === "delete"} onClose={() => setDialog(null)} title="Delete this recording?">
        <DeleteForm
          recording={recording}
          onDone={(message) => {
            setDialog(null);
            onRemove(recording.id);
            say(message);
          }}
          onCancel={() => setDialog(null)}
        />
      </Dialog>
    </li>
  );
}

/**
 * A card's menu of less frequent actions. It closes when one is chosen, on a click anywhere else and
 * on Escape, so only one is ever open, and the action never lands on a menu left open behind it.
 * Choosing puts the focus back on "More", which is where a dialog it opens returns the focus to.
 */
function MoreMenu({ label, children }: { label: string; children: (close: () => void) => ReactNode }) {
  const ref = useRef<HTMLDetailsElement>(null);
  const [open, setOpen] = useState(false);

  function close() {
    const details = ref.current;
    if (!details) return;
    details.open = false;
    details.querySelector("summary")?.focus();
  }

  // A click elsewhere closes it. (Escape is handled on the menu itself, below: the focus is inside it
  // while it is open, and that does not wait for the toggle event, which arrives a moment later.)
  useEffect(() => {
    if (!open) return;
    const details = ref.current;
    const outside = (event: PointerEvent) => {
      if (details && event.target instanceof Node && !details.contains(event.target)) details.open = false;
    };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  return (
    <details
      ref={ref}
      className={s.more}
      onToggle={(event) => setOpen(event.currentTarget.open)}
      onKeyDown={(event) => {
        if (event.key === "Escape" && event.currentTarget.open) close();
      }}
    >
      <summary className={ui.quiet} aria-label={label}>
        More
      </summary>
      <div className={s.moreMenu}>{children(close)}</div>
    </details>
  );
}

export function RenameForm({ recording, onDone }: { recording: Recording; onDone: (fresh: Recording | undefined, message: string) => void }) {
  const [title, setTitle] = useState(recording.title);
  const [problem, setProblem] = useState<string>();
  const [pending, setPending] = useState(false);
  return (
    <form
      className={ui.stack}
      noValidate
      onSubmit={async (event) => {
        event.preventDefault();
        if (pending) return;
        setPending(true);
        const result = await rename(recording, title);
        setPending(false);
        if (result.ok) return onDone(result.recording, result.message);
        if (result.field === "title") {
          setProblem(result.message);
          return focusField("title");
        }
        // Changed elsewhere: show what it is now, and close.
        onDone(result.recording, result.message);
      }}
    >
      <TextField id="title" label="Title" value={title} onChange={setTitle} error={problem} maxLength={limits.titleMax} autoFocus spellCheck />
      <Submit pending={pending} pendingText="Saving…">
        Save title
      </Submit>
    </form>
  );
}

export function DeleteForm({ recording, onDone, onCancel }: { recording: Recording; onDone: (message: string) => void; onCancel: () => void }) {
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  return (
    <div className={ui.stack}>
      <p>
        <strong>{recording.title}</strong> and its video go for good, and every link to it stops working at once. A course lesson that uses the video keeps it.
      </p>
      {problem ? <Notice tone="error">{problem}</Notice> : null}
      <div className={ui.inline}>
        <button type="button" className={ui.quiet} onClick={onCancel} autoFocus>
          Keep it
        </button>
        <button
          type="button"
          className={ui.danger}
          disabled={pending}
          onClick={async () => {
            setPending(true);
            const result = await remove(recording);
            setPending(false);
            if (result.ok) onDone(result.message);
            else setProblem(result.message);
          }}
        >
          {pending ? "Deleting…" : "Delete for good"}
        </button>
      </div>
    </div>
  );
}
