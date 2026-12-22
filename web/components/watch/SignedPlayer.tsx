"use client";

import { useCallback, useEffect, useRef, useState } from "react";

import { ui } from "@/components/app/ui";
import { describeFailure } from "@/components/auth/messages";
import { api, type Schemas } from "@/lib/api/client";
import { ENDED, attachPlaylist } from "@/lib/hls";

import { Watermark } from "./Watermark";
import s from "./watch.module.css";

type Playback = Schemas["PlaybackResponse"];
type State = { phase: "starting" } | { phase: "playing"; playback: Playback } | { phase: "over"; notice: string };

/**
 * A signed-in viewing of a video the person may see: their own recording, or one in a team they
 * are in. It starts when it appears, says it is still going every few seconds (and where it is, so
 * the next viewing resumes there), and ends when it goes away. The server decides all of that:
 * whenever the reason to watch goes (the recording deleted, taken out of the team) its next answer
 * says so, and the viewing stops with the sentence it gave. Every key the player needs comes from
 * the same check, so a player that holds one is out within the half minute a key lasts.
 */
export function SignedPlayer({ video, title }: { video: string; title: string }) {
  const [state, setState] = useState<State>({ phase: "starting" });
  const [attempt, setAttempt] = useState(0);
  const element = useRef<HTMLVideoElement>(null);
  const session = useRef<string | null>(null);

  // The viewing: started now, ended when this goes away (or is started again).
  useEffect(() => {
    let cancelled = false;
    setState({ phase: "starting" });
    void (async () => {
      const result = await api.playback.start(video);
      if (cancelled) {
        if (result.ok) void api.playback.stop(result.data.playback.session_id);
        return;
      }
      if (!result.ok) return setState({ phase: "over", notice: describeFailure(result.error) });
      session.current = result.data.playback.session_id;
      setState({ phase: "playing", playback: result.data.playback });
    })();
    return () => {
      cancelled = true;
      if (session.current) void api.playback.stop(session.current);
      session.current = null;
    };
  }, [video, attempt]);

  const playing = state.phase === "playing" ? state.playback : null;
  const over = useCallback((id: string, notice: string) => {
    if (session.current !== id) return;
    session.current = null;
    void api.playback.stop(id);
    setState({ phase: "over", notice });
  }, []);

  useEffect(() => {
    const target = element.current;
    if (!playing || !target) return;
    return attachPlaylist(target, playing.playlist_url, (notice) => over(playing.session_id, notice), playing.resume_from_seconds);
  }, [playing, over]);

  // Still going, and where it is. The answer is also how it finds out it is over, and why.
  useEffect(() => {
    if (!playing) return;
    let active = true;
    let pending = false;
    const timer = setInterval(async () => {
      if (pending || session.current !== playing.session_id) return;
      pending = true;
      try {
        const result = await api.playback.heartbeat(playing.session_id, Math.floor(element.current?.currentTime ?? 0));
        if (!active || result.ok) return;
        if (result.error.status === 409) over(playing.session_id, result.error.message);
        else if ([401, 403, 404].includes(result.error.status)) over(playing.session_id, ENDED);
      } finally {
        pending = false;
      }
    }, playing.heartbeat_interval_seconds * 1000);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [playing, over]);

  // A viewing has a length. When it is up the server stops giving keys, so say so rather than stall.
  useEffect(() => {
    if (!playing) return;
    const timer = setTimeout(() => over(playing.session_id, ENDED), Math.max(0, new Date(playing.expires_at).getTime() - Date.now()));
    return () => clearTimeout(timer);
  }, [playing, over]);

  if (state.phase === "starting") {
    return (
      <div role="status" className={s.board}>
        <p className={s.waiting}>One moment…</p>
      </div>
    );
  }

  if (state.phase === "over") {
    return (
      <div className={s.board}>
        <p role="status">{state.notice}</p>
        <button type="button" className={ui.quiet} onClick={() => setAttempt((n) => n + 1)}>
          Watch again
        </button>
      </div>
    );
  }

  return (
    <div className={s.screen}>
      <video ref={element} controls playsInline controlsList="nodownload" disablePictureInPicture aria-label={title} className={s.video} />
      <Watermark text={state.playback.watermark.text} />
    </div>
  );
}
