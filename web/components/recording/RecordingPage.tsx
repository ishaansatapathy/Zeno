"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useRef, useState } from "react";

import { doodles } from "@/components/art/peeps";
import { Card, Dialog, Empty, Failed, Loading, ui, useAnnounce } from "@/components/app/ui";
import { describeFailure } from "@/components/auth/messages";
import { Choice } from "@/components/forms/controls";
import { VISIBILITY, setVisibility, toggleComments, type Visibility } from "@/components/library/actions";
import { DeleteForm, RenameForm, SOURCE_TONE } from "@/components/library/RecordingCard";
import { clock, sourceName, type Recording } from "@/components/library/rows";
import { pollDelaySeconds, preparingText } from "@/components/share/state";
import { SignedPlayer } from "@/components/watch/SignedPlayer";
import { api } from "@/lib/api/client";

import { Links } from "./Links";
import { OwnerComments } from "./OwnerComments";
import s from "./recording.module.css";

type State = { phase: "loading" } | { phase: "missing" } | { phase: "failed"; message: string } | { phase: "ready"; recording: Recording };

const day = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });

/**
 * One recording, as its owner sees it: watch it, choose who may, make and revoke links, read and
 * tidy what people said, rename or delete it. While the video is still on its way the page checks
 * again by itself, less often the longer it waits, and shows the player once it is ready.
 */
export function RecordingPage({ id }: { id: string }) {
  const router = useRouter();
  const [state, setState] = useState<State>({ phase: "loading" });
  const [dialog, setDialog] = useState<"rename" | "delete" | null>(null);
  const [watching, setWatching] = useState(false);
  const [announcer, say] = useAnnounce();
  const busy = useRef(false);

  const load = useCallback(async () => {
    const result = await api.recordings.get(id);
    if (result.ok) return setState({ phase: "ready", recording: result.data.recording });
    if (result.error.status === 404) return setState({ phase: "missing" });
    setState({ phase: "failed", message: describeFailure(result.error) });
  }, [id]);

  useEffect(() => {
    void load();
  }, [load]);

  const recording = state.phase === "ready" ? state.recording : null;
  const waiting = recording ? ["capturing", "uploading", "processing"].includes(recording.status) : false;

  // Still on its way: look again, sooner at first and then less often.
  useEffect(() => {
    if (!waiting) return;
    let attempt = 0;
    let timer: ReturnType<typeof setTimeout>;
    let active = true;
    const next = () => {
      timer = setTimeout(async () => {
        const result = await api.recordings.get(id);
        if (!active) return;
        // An answer older than a change made here meanwhile (a rename) must not undo it on screen.
        if (result.ok) {
          const fresh = result.data.recording;
          setState((now) => (now.phase === "ready" && now.recording.version > fresh.version ? now : { phase: "ready", recording: fresh }));
        }
        attempt += 1;
        next();
      }, pollDelaySeconds(attempt) * 1000);
    };
    next();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [waiting, id]);

  const update = useCallback((fresh: Recording) => setState({ phase: "ready", recording: fresh }), []);

  if (state.phase === "loading") return <Loading />;
  if (state.phase === "failed") return <Failed message={state.message} retry={() => void load()} />;
  if (state.phase === "missing" || !recording) {
    return (
      <Empty
        art={doodles.clumsy}
        title="This recording isn't here."
        action={
          <Link href="/library" className="button">
            Back to your library
          </Link>
        }
      >
        It was deleted, or the address is wrong. Recordings are only ever shown to the person who made them.
      </Empty>
    );
  }

  async function changeVisibility(next: Visibility) {
    if (!recording || busy.current || next === recording.visibility) return;
    busy.current = true;
    const result = await setVisibility(recording, next);
    busy.current = false;
    if (result.recording) update(result.recording);
    say(result.message);
  }

  async function switchComments() {
    if (!recording || busy.current) return;
    busy.current = true;
    const result = await toggleComments(recording);
    busy.current = false;
    if (result.recording) update(result.recording);
    say(result.message);
  }

  const playable = recording.status === "ready" && recording.video_id ? recording.video_id : null;
  const tone = SOURCE_TONE[recording.source] ?? "sky";
  const facts = [
    sourceName(recording.source),
    day.format(new Date(recording.created_at)),
    recording.duration_seconds ? clock(recording.duration_seconds) : null,
    `${recording.view_count.toLocaleString()} ${recording.view_count === 1 ? "view" : "views"}`,
  ].filter(Boolean);

  return (
    <div className={s.page}>
      <Link href="/library" className={s.back}>
        Back to your library
      </Link>

      <header className={s.head}>
        <div>
          <h1 className={s.title}>{recording.title}</h1>
          <p className={s.meta}>{facts.join(", ")}</p>
        </div>
        <div className={ui.inline}>
          <button type="button" className={ui.quiet} onClick={() => setDialog("rename")}>
            Rename
          </button>
          <button type="button" className={ui.danger} onClick={() => setDialog("delete")}>
            Delete
          </button>
        </div>
      </header>

      <div className={s.layout}>
        <section aria-label="Video">
          {playable && watching ? (
            <SignedPlayer video={playable} title={recording.title} />
          ) : playable ? (
            <button type="button" className={s.cover} data-tone={tone} onClick={() => setWatching(true)} aria-label={`Play ${recording.title}`}>
              <svg viewBox="0 0 48 48" aria-hidden="true" focusable="false">
                <circle cx="24" cy="24" r="21" />
                <path d="M19.5 15.5 33.5 24 19.5 32.5Z" />
              </svg>
              {recording.duration_seconds ? <span className={s.length}>{clock(recording.duration_seconds)}</span> : null}
            </button>
          ) : (
            <NotReady recording={recording} tone={tone} />
          )}
        </section>

        <div className={s.side}>
          <Card title="Who can watch">
            <Choice name="visibility" legend="Who can watch" hideLegend options={VISIBILITY} value={recording.visibility} onChange={(next) => void changeVisibility(next)} />
          </Card>
          <Card title="Comments">
            <div className={ui.stack}>
              <p className={ui.muted}>
                {recording.comments_enabled
                  ? "On. People watching through a link can comment and react, once signed in."
                  : "Off. Viewers don\u2019t see the conversation; it is kept for when you turn them on."}
              </p>
              <p>
                <button type="button" className={ui.quiet} onClick={() => void switchComments()} aria-pressed={recording.comments_enabled}>
                  {recording.comments_enabled ? "Turn comments off" : "Turn comments on"}
                </button>
              </p>
            </div>
          </Card>
        </div>
      </div>

      <Links recording={recording} onRecording={update} say={say} />
      <OwnerComments recording={recording} say={say} />

      <Dialog open={dialog === "rename"} onClose={() => setDialog(null)} title="Rename">
        <RenameForm
          recording={recording}
          onDone={(fresh, message) => {
            if (fresh) update(fresh);
            if (message) say(message);
            setDialog(null);
          }}
        />
      </Dialog>
      <Dialog open={dialog === "delete"} onClose={() => setDialog(null)} title="Delete this recording?">
        <DeleteForm
          recording={recording}
          onDone={() => {
            setDialog(null);
            router.replace("/library");
          }}
          onCancel={() => setDialog(null)}
        />
      </Dialog>
      {announcer}
    </div>
  );
}

/** The frame where the video will be, saying what is happening to it. */
function NotReady({ recording, tone }: { recording: Recording; tone: string }) {
  if (recording.status === "failed") {
    return (
      <div className={s.frame} data-tone="blush">
        <p className={s.frameTitle}>It couldn&rsquo;t be prepared</p>
        <p>Something in this video stopped it being made ready to play. Record or upload it again; this one can be deleted.</p>
      </div>
    );
  }
  const text = preparingText(recording.status === "ready" ? "processing" : recording.status);
  return (
    <div className={s.frame} data-tone={tone} role="status">
      <p className={s.frameTitle}>{text.heading}</p>
      <p>{text.line}</p>
    </div>
  );
}
