// What can be done to a recording, as calls that say how they went in one sentence. Shared by the
// library's cards and a recording's own page, so both handle the same edge cases the same way.

import { describeFailure } from "@/components/auth/messages";
import { api } from "@/lib/api/client";
import { limits } from "@/lib/api/limits";

import { plainLink, type Link, type Recording } from "./rows";

export type Outcome = { ok: true; recording?: Recording; message: string } | { ok: false; message: string; field?: string; recording?: Recording };

const CHANGED_ELSEWHERE = "This recording changed somewhere else, so it was reloaded. Try again if you still want to.";

/**
 * After a `version_conflict` (another tab or device changed the recording first): the recording as
 * it is now, so the page shows that rather than what it guessed.
 */
async function reloaded(id: string): Promise<Outcome> {
  const fresh = await api.recordings.get(id);
  return { ok: false, message: CHANGED_ELSEWHERE, recording: fresh.ok ? fresh.data.recording : undefined };
}

/** Checks a title the way the API will, so a typo costs no round trip. */
export function titleProblem(raw: string): string | null {
  const title = raw.trim();
  if (!title) return "Give it a title.";
  if ([...title].length > limits.titleMax) return `A title can be at most ${limits.titleMax} characters.`;
  return null;
}

export async function rename(recording: Recording, raw: string): Promise<Outcome> {
  const title = raw.trim();
  if (title === recording.title) return { ok: true, message: "" };
  const problem = titleProblem(title);
  if (problem) return { ok: false, message: problem, field: "title" };
  const result = await api.recordings.rename(recording.id, recording.version, title);
  if (result.ok) return { ok: true, recording: result.data.recording, message: `Renamed to ${result.data.recording.title}.` };
  if (result.error.code === "version_conflict") return reloaded(recording.id);
  return { ok: false, message: result.error.fields.title ?? describeFailure(result.error), field: result.error.fields.title ? "title" : undefined };
}

export type Visibility = "private" | "link" | "public";

export const VISIBILITY: { value: Visibility; title: string; line: string }[] = [
  { value: "private", title: "Only me", line: "Nobody else can watch. Every link stops working until you change this." },
  { value: "link", title: "Anyone with a link", line: "People you send a link to can watch, without an account." },
  { value: "public", title: "Public", line: "Anyone can watch it, with or without a link." },
];

export async function setVisibility(recording: Recording, visibility: Visibility): Promise<Outcome> {
  if (visibility === recording.visibility) return { ok: true, message: "" };
  const result = await api.recordings.setVisibility(recording.id, recording.version, visibility);
  if (result.ok) {
    const said = visibility === "private" ? "Only you can watch it now." : visibility === "link" ? "Anyone with a link can watch it now." : "It's public now.";
    return { ok: true, recording: result.data.recording, message: said };
  }
  if (result.error.code === "version_conflict") return reloaded(recording.id);
  return { ok: false, message: describeFailure(result.error) };
}

/** Opens or closes the conversation under a recording's links. What was said is kept either way. */
export async function toggleComments(recording: Recording): Promise<Outcome> {
  const next = !recording.comments_enabled;
  const result = await api.recordings.setComments(recording.id, recording.version, next);
  if (result.ok) {
    return {
      ok: true,
      recording: result.data.recording,
      message: next ? "Comments are on." : "Comments are off. What was said is kept, and comes back if you turn them on.",
    };
  }
  if (result.error.code === "version_conflict") return reloaded(recording.id);
  return { ok: false, message: describeFailure(result.error) };
}

export async function remove(recording: Recording): Promise<Outcome> {
  const result = await api.recordings.remove(recording.id);
  // Gone already (deleted in another tab) is the outcome that was asked for.
  if (result.ok || result.error.status === 404) return { ok: true, message: `Deleted ${recording.title}.` };
  return { ok: false, message: describeFailure(result.error) };
}

export type Copied = { ok: true; url: string; recording?: Recording } | { ok: false; message: string; url?: string };

/**
 * The link to hand out for a recording, on the clipboard: the plain one (no password, no end date)
 * if there is one, or a new one. Making the first link switches a private recording to "link",
 * which is an edit, so the fresh recording comes back too, or the next rename would be refused as
 * out of date. When the browser will not write to the clipboard, the address comes back to show.
 */
export async function copyLink(recording: Recording): Promise<Copied> {
  const listed = await api.links.list(recording.id);
  if (!listed.ok) return { ok: false, message: describeFailure(listed.error) };
  let link: Link | undefined = plainLink(listed.data.links);
  let fresh: Recording | undefined;
  if (!link) {
    const made = await api.links.create(recording.id, { id: crypto.randomUUID() });
    if (!made.ok) return { ok: false, message: describeFailure(made.error) };
    link = made.data.link;
    const reread = await api.recordings.get(recording.id);
    if (reread.ok) fresh = reread.data.recording;
  }
  try {
    await navigator.clipboard.writeText(link.url);
  } catch {
    return { ok: false, message: "Your browser didn't let the page copy. Copy the link from the box.", url: link.url };
  }
  return { ok: true, url: link.url, recording: fresh };
}
