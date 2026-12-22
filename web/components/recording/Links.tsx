"use client";

import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";

import { Card, Dialog, Failed, Loading, Tag, ui } from "@/components/app/ui";
import { describeFailure } from "@/components/auth/messages";
import { Choice, Notice, PasswordField, Submit, focusField, type ChoiceOption } from "@/components/forms/controls";
import type { Link as ShareLink, Recording } from "@/components/library/rows";
import { ago } from "@/components/share/conversation";
import { api } from "@/lib/api/client";

import s from "./recording.module.css";

type Ends = "never" | "day" | "week" | "month";

const ENDS: readonly ChoiceOption<Ends>[] = [
  { value: "never", title: "Never", line: "Until you revoke it." },
  { value: "day", title: "In a day", line: "24 hours from now." },
  { value: "week", title: "In a week", line: "7 days from now." },
  { value: "month", title: "In 30 days", line: "30 days from now." },
];

const DAYS: Record<Ends, number | null> = { never: null, day: 1, week: 7, month: 30 };

/** A link's password: the API takes 4 to 128 characters (docs/backend.md, Share links API). */
const PASSWORD_MIN = 4;
const PASSWORD_MAX = 128;

const STATE_NAME: Record<ShareLink["state"], string> = { active: "Open", expired: "Ended", revoked: "Revoked" };

const when = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

/**
 * A recording's links: each one a way in for whoever holds it, with no account. Make one (with a
 * password, an end, or both), copy it, revoke it. Revoked and ended links stay listed, struck
 * through, so the owner can see what was handed out.
 */
export function Links({ recording, onRecording, say }: { recording: Recording; onRecording: (recording: Recording) => void; say: (text: string) => void }) {
  const [links, setLinks] = useState<ShareLink[] | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  const [revoking, setRevoking] = useState<ShareLink | null>(null);

  // Read again when who may watch changes: going private switches every link off, and back on.
  const load = useCallback(async () => {
    const result = await api.links.list(recording.id);
    if (result.ok) {
      setLinks(result.data.links);
      setFailure(null);
    } else {
      setFailure(describeFailure(result.error));
    }
  }, [recording.id, recording.visibility]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    void load();
  }, [load]);

  async function copy(link: ShareLink, input: HTMLInputElement | null) {
    try {
      await navigator.clipboard.writeText(link.url);
      say("Link copied.");
    } catch {
      input?.focus();
      input?.select();
      say("Copying was not allowed here. The link is selected: copy it with your keyboard.");
    }
  }

  async function made(link: ShareLink, visibility: string) {
    setMaking(false);
    setLinks((now) => [link, ...(now ?? []).filter((other) => other.id !== link.id)]);
    let copied = true;
    try {
      await navigator.clipboard.writeText(link.url);
    } catch {
      copied = false;
    }
    say(copied ? "Link made and copied." : "Link made. Copy it from the list.");
    // Making a link for a private recording opens it to links, in the same step.
    if (visibility !== recording.visibility) {
      const fresh = await api.recordings.get(recording.id);
      if (fresh.ok) onRecording(fresh.data.recording);
    }
  }

  async function revoke(link: ShareLink) {
    const result = await api.links.revoke(recording.id, link.id);
    setRevoking(null);
    if (result.ok || result.error.status === 404) {
      say("Link revoked. Anyone watching through it is stopped within half a minute.");
      return load();
    }
    say(describeFailure(result.error));
  }

  return (
    <section id="links" aria-labelledby="links-title" className={s.section}>
      <div className={s.sectionHead}>
        <h2 id="links-title" className={s.sectionTitle}>
          Links and passwords
        </h2>
        <button type="button" className="button" onClick={() => setMaking(true)}>
          Make a link
        </button>
      </div>
      <p className={ui.muted}>
        Whoever holds a link can watch, with no account. Give one a password or an end, and revoke it whenever you like: the others keep working.
      </p>
      {recording.visibility === "private" && links && links.length > 0 ? (
        <Notice>Only you can watch this now, so every link is switched off. Choose &ldquo;Anyone with a link&rdquo; to switch them back on.</Notice>
      ) : null}
      <Card>
        {failure && !links ? (
          <Failed message={failure} retry={() => void load()} />
        ) : !links ? (
          <Loading />
        ) : links.length === 0 ? (
          <p className={ui.muted}>No links yet. Make one to send this recording to someone.</p>
        ) : (
          <ul className={ui.rows} aria-label="Links">
            {links.map((link) => (
              <LinkRow key={link.id} link={link} paused={recording.visibility === "private"} onCopy={copy} onRevoke={() => setRevoking(link)} />
            ))}
          </ul>
        )}
      </Card>

      <Dialog open={making} onClose={() => setMaking(false)} title="Make a link">
        {making ? <MakeLinkForm recording={recording} onMade={made} /> : null}
      </Dialog>

      <Dialog open={revoking !== null} onClose={() => setRevoking(null)} title="Revoke this link?">
        <div className={ui.stack}>
          <p>Nobody can open it again, and anyone watching through it now is stopped within about half a minute. Your other links keep working.</p>
          <div className={ui.inline}>
            <button type="button" className={ui.quiet} onClick={() => setRevoking(null)} autoFocus>
              Keep it
            </button>
            <button type="button" className={ui.danger} onClick={() => revoking && void revoke(revoking)}>
              Revoke link
            </button>
          </div>
        </div>
      </Dialog>
    </section>
  );
}

function LinkRow({
  link,
  paused,
  onCopy,
  onRevoke,
}: {
  link: ShareLink;
  /** The recording is private: an open link is switched off until it is shared again. */
  paused: boolean;
  onCopy: (link: ShareLink, input: HTMLInputElement | null) => void;
  onRevoke: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const open = link.state === "active";
  const name = open && paused ? "Off while private" : STATE_NAME[link.state];
  return (
    <li className={s.link} data-state={link.state}>
      <div className={s.linkMain}>
        <input ref={input} className={s.url} readOnly value={link.url} aria-label={`${name} link`} onFocus={(event) => event.currentTarget.select()} />
        <div className={s.tags}>
          <Tag tone={open && !paused ? "sage" : "sheet"}>{name}</Tag>
          {link.has_password ? <Tag tone="lilac">Password</Tag> : null}
          {link.expires_at ? (
            <Tag>
              {link.state === "expired" ? "Ended" : "Ends"} {when.format(new Date(link.expires_at))}
            </Tag>
          ) : null}
          <span className={ui.muted}>Made {ago(link.created_at)}</span>
        </div>
      </div>
      {open ? (
        <div className={ui.inline}>
          <button type="button" className={ui.quiet} onClick={() => onCopy(link, input.current)}>
            Copy
          </button>
          <button type="button" className={ui.quiet} onClick={onRevoke}>
            Revoke
          </button>
        </div>
      ) : null}
    </li>
  );
}

/**
 * The link's details. Its id is chosen here, once for the same details, so pressing again after a
 * dropped answer gives back the link already made rather than a second one.
 */
function MakeLinkForm({ recording, onMade }: { recording: Recording; onMade: (link: ShareLink, visibility: string) => void }) {
  const [password, setPassword] = useState("");
  const [ends, setEnds] = useState<Ends>("never");
  const [problem, setProblem] = useState<string>();
  const [failure, setFailure] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const attempt = useRef<{ key: string; id: string; expiresAt: string | null } | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (pending) return;
    if (password && (password.length < PASSWORD_MIN || password.length > PASSWORD_MAX)) {
      setProblem(`Use ${PASSWORD_MIN} to ${PASSWORD_MAX} characters, or leave it empty for no password.`);
      return focusField("link-password");
    }
    setProblem(undefined);
    setFailure(null);
    const key = `${ends}\n${password}`;
    if (attempt.current?.key !== key) {
      const days = DAYS[ends];
      attempt.current = { key, id: crypto.randomUUID(), expiresAt: days ? new Date(Date.now() + days * 86_400_000).toISOString() : null };
    }
    const { id, expiresAt } = attempt.current;
    setPending(true);
    const result = await api.links.create(recording.id, { id, password: password || null, expires_at: expiresAt });
    setPending(false);
    if (result.ok) return onMade(result.data.link, result.data.recording_visibility);
    const field = result.error.fields.password;
    if (field) {
      setProblem(field);
      return focusField("link-password");
    }
    setFailure(describeFailure(result.error));
  }

  return (
    <form className={ui.stack} onSubmit={submit} noValidate>
      {failure ? <Notice tone="error">{failure}</Notice> : null}
      <PasswordField
        id="link-password"
        label="Password (optional)"
        value={password}
        onChange={(next) => {
          setPassword(next);
          setProblem(undefined);
        }}
        error={problem}
        hint="Whoever opens the link is asked for it. Send it separately."
      />
      <Choice name="ends" legend="The link ends" options={ENDS} value={ends} onChange={setEnds} />
      <Submit pending={pending} pendingText="Making it…">
        Make and copy the link
      </Submit>
    </form>
  );
}
