type Kind = "play_start" | "first_frame" | "rebuffer_start" | "rebuffer_end" | "quality_change" | "error" | "seek" | "watch_time" | "ended";
type Event = { seq: number; kind: Kind; value?: number };

const FLUSH_MS = 15_000;
const BATCH = 24;
const QUEUE = 96;
const MAX_SEQ = 8191;

/** Install observers for a single player. Metrics are best effort and never block playback. */
export function observePlayback(video: HTMLVideoElement, playlistUrl: string) {
  let playlist: URL;
  try {
    playlist = new URL(playlistUrl, window.location.origin);
  } catch {
    return null;
  }
  const session = /^\/v1\/play\/([0-9a-f-]{36})\/master\.m3u8$/i.exec(playlist.pathname)?.[1];
  const token = playlist.searchParams.get("t");
  if (playlist.origin !== window.location.origin || !session || !token) return null;

  const endpoint = `/v1/play/${session}/events`;
  const started = performance.now();
  let seq = 0;
  let queue: Event[] = [];
  let inFlight = false;
  let closed = false;
  let framed = false;
  let ended = false;
  let buffering: number | null = null;
  let watched = 0;
  let previous: { at: number; position: number } | null = null;
  let quality: number | null = null;

  function add(kind: Kind, value?: number) {
    if (closed || seq > MAX_SEQ || queue.length >= QUEUE) return;
    queue.push({ seq: seq++, kind, ...(value === undefined ? {} : { value }) });
  }

  function sample() {
    if (video.paused || video.seeking || buffering !== null || !Number.isFinite(video.currentTime)) {
      previous = null;
      return;
    }
    const next = { at: performance.now(), position: video.currentTime };
    if (previous) {
      const mediaMs = (next.position - previous.position) * 1000;
      const wallMs = Math.min(next.at - previous.at, FLUSH_MS) * Math.min(Math.max(video.playbackRate, 0), 2);
      if (mediaMs > 0 && mediaMs <= wallMs + 250) watched += Math.min(mediaMs, wallMs);
    }
    previous = next;
  }

  function collectWatchTime() {
    sample();
    const value = Math.min(40_000, Math.floor(watched));
    if (value > 0) add("watch_time", value);
    watched = 0;
  }

  function flush(leaving = false) {
    collectWatchTime();
    if (queue.length === 0 || (inFlight && !leaving)) return;
    if (leaving) {
      for (let offset = 0; offset < queue.length; offset += BATCH) send(queue.slice(offset, offset + BATCH), true);
    } else {
      send(queue.slice(0, BATCH), false);
    }
  }

  function send(batch: Event[], leaving: boolean) {
    const body = JSON.stringify({ token, events: batch });
    if (leaving && typeof navigator.sendBeacon === "function") {
      try {
        if (navigator.sendBeacon(endpoint, new Blob([body], { type: "application/json" }))) return;
      } catch {
        // Some browsers reject a beacon without queuing it.
      }
    }
    void (async () => {
      if (!leaving) inFlight = true;
      try {
        const response = await fetch(endpoint, { method: "POST", headers: { "Content-Type": "application/json" }, body, keepalive: leaving });
        if (response.ok || (response.status >= 400 && response.status < 500 && response.status !== 429)) {
          const acknowledged = new Set(batch.map((event) => event.seq));
          queue = queue.filter((event) => !acknowledged.has(event.seq));
        }
      } catch {
        // The next interval sends the same sequence numbers.
      } finally {
        if (!leaving) inFlight = false;
      }
    })();
  }

  function frame() {
    if (framed || closed) return;
    framed = true;
    add("first_frame", Math.min(120_000, Math.round(performance.now() - started)));
  }

  function waiting() {
    if (!framed || video.paused || video.seeking || buffering !== null) return;
    previous = null;
    buffering = performance.now();
    add("rebuffer_start");
  }

  function playing() {
    if (typeof video.requestVideoFrameCallback !== "function") frame();
    stopBuffering();
    sample();
  }

  function stopBuffering() {
    if (buffering === null) return;
    add("rebuffer_end", Math.min(120_000, Math.round(performance.now() - buffering)));
    buffering = null;
  }
  function pause() { previous = null; stopBuffering(); }
  function seeked() {
    if (Number.isFinite(video.currentTime)) add("seek", Math.min(86_400, Math.max(0, Math.round(video.currentTime))));
    sample();
  }
  function finish() {
    if (ended) return;
    ended = true;
    stopBuffering();
    add("ended");
    flush();
  }
  const leaving = () => flush(true);
  const listeners = { timeupdate: sample, waiting, playing, seeking: pause, seeked, pause, ended: finish };
  const frameHandle = typeof video.requestVideoFrameCallback === "function" ? video.requestVideoFrameCallback(frame) : null;
  for (const [name, listener] of Object.entries(listeners)) video.addEventListener(name, listener);
  window.addEventListener("pagehide", leaving);
  const timer = window.setInterval(() => flush(), FLUSH_MS);
  // React can probe an effect with an immediate mount/cleanup before a real player starts.
  queueMicrotask(() => add("play_start"));

  return {
    quality(height: number) {
      if (!Number.isInteger(height) || height <= 0 || height > 4320 || height === quality) return;
      quality = height;
      add("quality_change", height);
    },
    error(category: 1 | 2 | 3 | 4) { add("error", category); },
    close() {
      if (queue.length || seq > 0) {
        stopBuffering();
        if (!ended) add("ended");
        flush(true);
      }
      closed = true;
      window.clearInterval(timer);
      window.removeEventListener("pagehide", leaving);
      for (const [name, listener] of Object.entries(listeners)) video.removeEventListener(name, listener);
      if (frameHandle !== null) video.cancelVideoFrameCallback(frameHandle);
    },
  };
}
