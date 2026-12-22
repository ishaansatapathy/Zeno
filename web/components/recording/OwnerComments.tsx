"use client";

import { useCallback, useEffect, useState } from "react";

import { Card, Dialog, Failed, Loading, ui } from "@/components/app/ui";
import { describeFailure } from "@/components/auth/messages";
import type { Recording } from "@/components/library/rows";
import { ago, atLabel, mergeComments, removeComment, type Comment } from "@/components/share/conversation";
import { api } from "@/lib/api/client";

import s from "./recording.module.css";

type Thread = { comments: Comment[]; next: string | null };

/**
 * What people said under the recording's links, newest first, as its owner sees it: every comment
 * and reaction, each of which the owner may delete. Turning comments off hides the conversation
 * from viewers but keeps it, so it is still listed here.
 */
export function OwnerComments({ recording, say }: { recording: Recording; say: (text: string) => void }) {
  const [thread, setThread] = useState<Thread | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [deleting, setDeleting] = useState<Comment | null>(null);

  const load = useCallback(async () => {
    const result = await api.recordings.comments(recording.id, { limit: 20 });
    if (result.ok) {
      setThread({ comments: result.data.comments, next: result.data.next_cursor ?? null });
      setFailure(null);
    } else {
      setFailure(describeFailure(result.error));
    }
  }, [recording.id]);

  useEffect(() => {
    void load();
  }, [load]);

  async function more() {
    if (!thread?.next || loadingMore) return;
    setLoadingMore(true);
    const result = await api.recordings.comments(recording.id, { limit: 20, cursor: thread.next });
    setLoadingMore(false);
    if (!result.ok) return say(describeFailure(result.error));
    setThread((now) => ({ comments: mergeComments(now?.comments ?? [], result.data.comments), next: result.data.next_cursor ?? null }));
  }

  async function remove(comment: Comment) {
    const result = await api.comments.remove(comment.id);
    setDeleting(null);
    if (result.ok || result.error.status === 404) {
      setThread((now) => (now ? { ...now, comments: removeComment(now.comments, comment.id) } : now));
      return say(comment.kind === "reaction" ? "Reaction removed." : "Comment deleted.");
    }
    say(describeFailure(result.error));
  }

  return (
    <section aria-labelledby="comments-title" className={s.section}>
      <div className={s.sectionHead}>
        <h2 id="comments-title" className={s.sectionTitle}>
          What people said
        </h2>
      </div>
      {!recording.comments_enabled ? (
        <p className={ui.muted}>Comments are off, so viewers don&rsquo;t see these. Nothing is lost: turning them on brings the conversation back.</p>
      ) : null}
      <Card>
        {failure && !thread ? (
          <Failed message={failure} retry={() => void load()} />
        ) : !thread ? (
          <Loading />
        ) : thread.comments.length === 0 ? (
          <p className={ui.muted}>Nothing yet. Comments and reactions left by people watching through a link show up here.</p>
        ) : (
          <ul className={ui.rows} aria-label="Comments and reactions">
            {thread.comments.map((comment) => (
              <li key={comment.id} className={s.comment}>
                <div>
                  <p>
                    <strong>{comment.author.name}</strong>{" "}
                    <span className={ui.muted}>
                      {ago(comment.created_at)}
                      {comment.at_ms != null ? `, at ${atLabel(comment.at_ms)}` : ""}
                    </span>
                  </p>
                  {comment.kind === "reaction" ? (
                    <p className={s.emoji}>
                      <span role="img" aria-label={`Reacted ${comment.emoji ?? ""}`}>
                        {comment.emoji}
                      </span>
                    </p>
                  ) : (
                    <p className={s.commentBody}>{comment.body}</p>
                  )}
                </div>
                {comment.can_delete ? (
                  <button type="button" className={ui.quiet} onClick={() => setDeleting(comment)} aria-label={`Delete what ${comment.author.name} said`}>
                    Delete
                  </button>
                ) : null}
              </li>
            ))}
          </ul>
        )}
        {thread?.next ? (
          <p>
            <button type="button" className={ui.quiet} onClick={() => void more()} disabled={loadingMore}>
              {loadingMore ? "Loading…" : "Show older"}
            </button>
          </p>
        ) : null}
      </Card>

      <Dialog open={deleting !== null} onClose={() => setDeleting(null)} title={deleting?.kind === "reaction" ? "Remove this reaction?" : "Delete this comment?"}>
        <div className={ui.stack}>
          <p>It goes for good, for everyone watching.</p>
          <div className={ui.inline}>
            <button type="button" className={ui.quiet} onClick={() => setDeleting(null)} autoFocus>
              Keep it
            </button>
            <button type="button" className={ui.danger} onClick={() => deleting && void remove(deleting)}>
              {deleting?.kind === "reaction" ? "Remove" : "Delete"}
            </button>
          </div>
        </div>
      </Dialog>
    </section>
  );
}
