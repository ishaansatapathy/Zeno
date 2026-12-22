"use client";

import Link from "next/link";
import { useEffect, useState } from "react";

import { doodles } from "@/components/art/peeps";
import { describeFailure } from "@/components/auth/messages";
import { Empty, Failed, Loading, useAnnounce, ui } from "@/components/app/ui";
import { api, type Schemas } from "@/lib/api/client";
import { formatBytes, percentUsed } from "@/lib/bytes";

import s from "./library.module.css";
import { RecordingCard } from "./RecordingCard";
import { SOURCES } from "./rows";
import { useLibrary, type Filter } from "./useLibrary";

const FILTERS: { value: Filter; label: string }[] = [{ value: "all", label: "Everything" }, ...SOURCES];

/** The signed-in person's recordings, newest first, with what they can do to each. */
export function Library() {
  const [filter, setFilter] = useState<Filter>("all");
  const { library, reload, loadMore, replace, remove } = useLibrary(filter);
  const [announcer, say] = useAnnounce();

  return (
    <div className={s.library}>
      <div className={s.toolbar}>
        <div role="group" aria-label="Show" className={s.filters}>
          {FILTERS.map((option) => (
            <button key={option.value} type="button" aria-pressed={filter === option.value} onClick={() => setFilter(option.value)} className={s.filter}>
              {option.label}
            </button>
          ))}
        </div>
        <Storage />
      </div>

      {library.phase === "loading" ? <Loading>Opening your library…</Loading> : null}
      {library.phase === "failed" && library.failure ? <Failed message={describeFailure(library.failure)} retry={() => void reload()} /> : null}

      {library.phase === "ready" && library.rows.length === 0 ? (
        filter === "all" ? (
          <Empty
            art={doodles.levitate}
            title="Nothing recorded yet."
            action={
              <>
                <Link href="/studio" className="button">
                  Start recording
                </Link>
              </>
            }
          >
            <p>Record with the Chrome extension or the desktop studio, go live, or hold a meeting. Whatever you make lands here, with a link ready to send.</p>
          </Empty>
        ) : (
          <p className={ui.muted}>Nothing here from {FILTERS.find((option) => option.value === filter)?.label.toLowerCase()} yet.</p>
        )
      ) : null}

      {library.rows.length > 0 ? (
        <ul className={s.grid} aria-label="Recordings">
          {library.rows.map((recording) => (
            <RecordingCard key={recording.id} recording={recording} onChange={replace} onRemove={remove} say={say} />
          ))}
        </ul>
      ) : null}

      {library.more ? (
        <div className={s.moreRow}>
          <button type="button" className={ui.quiet} onClick={() => void loadMore()} disabled={library.loadingMore}>
            {library.loadingMore ? "Loading…" : "Show older recordings"}
          </button>
        </div>
      ) : null}
      {library.phase === "ready" && library.failure ? <Failed message={describeFailure(library.failure)} retry={() => void loadMore()} /> : null}
      {announcer}
    </div>
  );
}

/** How much of their storage the person has used, as a pencilled bar. */
function Storage() {
  const [usage, setUsage] = useState<Schemas["StorageUsage"] | null>(null);
  useEffect(() => {
    let live = true;
    void api.account.storage().then((result) => {
      if (live && result.ok) setUsage(result.data.storage);
    });
    return () => {
      live = false;
    };
  }, []);
  if (!usage) return null;
  const percent = percentUsed(usage.used_bytes, usage.quota_bytes);
  return (
    <div className={s.storage}>
      <p>
        <strong>{formatBytes(usage.used_bytes)}</strong> of {formatBytes(usage.quota_bytes)} used
      </p>
      <div className={s.meter} role="meter" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} aria-label="Storage used" data-full={percent >= 90 ? "" : undefined}>
        <span style={{ width: `${percent}%` }} />
      </div>
    </div>
  );
}
