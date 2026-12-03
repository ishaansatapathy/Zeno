"use client";

import { useEffect, useRef, useState } from "react";

import { download, exportVideo, importStill, loadStills, localDraft, sampleVideo } from "@/lib/studio/media";
import { canSendVideo, models, planEdit, type Provider } from "@/lib/studio/planner";
import {
  clamp, draftFromPlan, emptyProject, MAX_CUES, MAX_PROJECT_BYTES, MAX_STILLS, neutralGrade, normalizeCue, outputSize, palettes, restoreProject,
  reviseCue, timecode, type Cue, type Grade, type Project,
} from "@/lib/studio/project";
import { renderFrame } from "@/lib/studio/render";
import { useSession } from "@/lib/session";

import styles from "./studio.module.css";

type DraftMode = "local" | Provider;
type History = { past: Project[]; present: Project; future: Project[] };
type Source = { file: File; url: string };
const initialHistory = (present: Project): History => ({ past: [], present, future: [] });
const gradeControls: { name: keyof Grade; title: string; min: number; max: number }[] = [
  { name: "exposure", title: "Exposure", min: -0.35, max: 0.35 },
  { name: "contrast", title: "Contrast", min: 0.8, max: 1.3 },
  { name: "saturation", title: "Saturation", min: 0.65, max: 1.4 },
  { name: "warmth", title: "Warmth", min: -0.3, max: 0.3 },
];
const cueLabel = (cue: Cue) => cue.kind === "zoom" ? "Punch-in" : cue.title || "Diagram";

function message(error: unknown) {
  if (error instanceof Error && error.name === "TimeoutError") return "The provider took too long to respond.";
  if (error instanceof TypeError) return "The operation could not connect or read the media. Try again.";
  return error instanceof Error ? error.message : "The operation could not finish.";
}

export function Studio() {
  const { session } = useSession();
  const canEdit = session.status === "signed-in" && (session.user.role === "creator" || session.user.role === "admin");
  const [source, setSource] = useState<Source>();
  const [duration, setDuration] = useState(0);
  const [clock, setClock] = useState(0);
  const [history, setHistory] = useState<History>();
  const [selectedId, setSelectedId] = useState<string>();
  const [playing, setPlaying] = useState(false);
  const [original, setOriginal] = useState(false);
  const [brief, setBrief] = useState("");
  const [notes, setNotes] = useState("");
  const [mode, setMode] = useState<DraftMode>("local");
  const [key, setKey] = useState("");
  const [model, setModel] = useState("");
  const [sendAudio, setSendAudio] = useState(true);
  const [busy, setBusy] = useState<"draft" | "export" | "image" | "project">();
  const [progress, setProgress] = useState(0);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const video = useRef<HTMLVideoElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const images = useRef(new Map<string, HTMLImageElement>());
  const operation = useRef<AbortController>(null);
  const shot = useRef<{ project?: Project; original: boolean }>({ original: false });
  const project = history?.present;
  const selected = project?.cues.find((cue) => cue.id === selectedId);
  const size = outputSize(project?.aspect ?? "wide");

  useEffect(() => () => operation.current?.abort(), []);
  useEffect(() => {
    if (source) return () => URL.revokeObjectURL(source.url);
  }, [source]);

  useEffect(() => {
    shot.current = { project, original };
    const media = video.current;
    const ctx = canvas.current?.getContext("2d", { alpha: false });
    if (media && ctx && project) renderFrame(ctx, media, project, original, images.current);
  }, [project, original]);

  useEffect(() => {
    if (!project) {
      images.current.clear();
      return;
    }
    let current = true;
    void loadStills(project, images.current).then((ready) => {
      if (!current) return;
      images.current = ready;
      const media = video.current;
      const ctx = canvas.current?.getContext("2d", { alpha: false });
      if (media && ctx) renderFrame(ctx, media, project, shot.current.original, ready);
    }, () => { if (current) setError("A still in this project could not be decoded."); });
    return () => { current = false; };
  }, [project]);

  useEffect(() => {
    const media = video.current;
    if (!media) return;
    let id = 0;
    let lastClock = -1;
    const draw = () => {
      const ctx = canvas.current?.getContext("2d", { alpha: false });
      const state = shot.current;
      if (ctx && state.project) {
        if (media.currentTime >= state.project.end && !media.paused) media.pause();
        renderFrame(ctx, media, state.project, state.original, images.current);
      }
      if (Math.abs(media.currentTime - lastClock) > 0.065 || media.paused) {
        lastClock = media.currentTime;
        setClock(media.currentTime);
      }
      if (!media.paused && !media.ended) id = requestAnimationFrame(draw);
    };
    const refresh = () => {
      cancelAnimationFrame(id);
      draw();
    };
    for (const event of ["loadeddata", "seeked", "play", "pause", "ended"]) media.addEventListener(event, refresh);
    return () => {
      cancelAnimationFrame(id);
      for (const event of ["loadeddata", "seeked", "play", "pause", "ended"]) media.removeEventListener(event, refresh);
    };
  }, [source]);

  function replace(next: Project) {
    setHistory((current) => current && current.present !== next
      ? { past: [...current.past.slice(-39), current.present], present: next, future: [] } : current);
    setOriginal(false);
  }

  function update(change: Partial<Project>) {
    if (project) replace({ ...project, ...change });
  }

  function moveHistory(forward: boolean) {
    setHistory((current) => {
      if (!current) return current;
      if (forward) {
        const [present, ...future] = current.future;
        return present ? { past: [...current.past, current.present], present, future } : current;
      }
      const present = current.past.at(-1);
      return present ? { past: current.past.slice(0, -1), present, future: [current.present, ...current.future] } : current;
    });
  }

  function importVideo(file?: File) {
    if (!file || busy) return;
    if (!file.type.startsWith("video/") && !/\.(mp4|webm|mov|m4v|ogv|mkv)$/i.test(file.name)) {
      setError("Choose a video file.");
      return;
    }
    setError("");
    setNotice("");
    setHistory(undefined);
    setDuration(0);
    setClock(0);
    setPlaying(false);
    setOriginal(false);
    setSelectedId(undefined);
    setSource({ file, url: URL.createObjectURL(file) });
  }

  function seek(time: number) {
    if (!video.current || !duration) return;
    video.current.currentTime = clamp(time, 0, duration);
    setClock(video.current.currentTime);
  }

  async function togglePlayback() {
    const media = video.current;
    if (!media || !project) return;
    if (!media.paused) return media.pause();
    if (media.currentTime < project.start || media.currentTime >= project.end - 0.02) seek(project.start);
    try { await media.play(); } catch { setError("Playback could not start."); }
  }

  function addCue(kind: Exclude<Cue["kind"], "still">) {
    if (!project || project.cues.length >= MAX_CUES) return;
    const start = clamp(clock - 0.35, project.start, Math.max(project.start, project.end - 0.35));
    const id = crypto.randomUUID();
    const cue = normalizeCue({
      kind, start, end: Math.min(start + (kind === "diagram" ? 7 : 3.5), project.end),
      title: kind === "title" ? "New title" : "Process", labels: kind === "diagram" ? ["Start", "Next step"] : [],
    }, duration, id);
    if (cue) {
      update({ cues: [...project.cues, cue] });
      setSelectedId(id);
    }
  }

  async function addStill(file?: File) {
    if (!file || !project || operation.current ||
      project.cues.length >= MAX_CUES || project.cues.filter((cue) => cue.kind === "still").length >= MAX_STILLS) return;
    const controller = new AbortController();
    operation.current = controller;
    setBusy("image");
    setError("");
    setNotice("");
    video.current?.pause();
    try {
      const image = await importStill(file);
      controller.signal.throwIfAborted();
      const start = clamp(clock, project.start, Math.max(project.start, project.end - 0.35));
      const cue = normalizeCue({
        kind: "still", start, end: Math.min(start + 2.5, project.end), title: file.name, image,
      }, duration, crypto.randomUUID());
      if (cue) {
        update({ cues: [...project.cues, cue] });
        choose(cue);
      }
    } catch (cause) {
      if (!controller.signal.aborted) setError(message(cause));
    } finally {
      operation.current = null;
      setBusy(undefined);
    }
  }

  function changeCue(cue: Cue, change: Partial<Cue>) {
    const revised = normalizeCue({ ...cue, ...change }, duration, cue.id);
    if (revised && project) update({ cues: project.cues.map((item) => item.id === cue.id ? revised : item) });
    else setError("Keep the cue within the source and provide its required text.");
  }

  async function makeDraft(revision?: Cue) {
    if (!source || !project || operation.current) return;
    if (mode !== "local" && !key.trim()) {
      setError("Enter a provider API key or switch to Local grade.");
      return;
    }
    const controller = new AbortController();
    operation.current = controller;
    setBusy("draft");
    setError("");
    setNotice("");
    video.current?.pause();
    try {
      if (revision && mode !== "local") {
        const plan = await planEdit({ provider: mode, key, model: model || models[mode], brief, notes, revision }, project, [], controller.signal);
        controller.signal.throwIfAborted();
        const revised = reviseCue(plan, project, revision, duration);
        replace(revised);
        setNotice("Selected cue updated.");
        const cue = revised.cues.find((item) => item.id === revision.id);
        if (cue) choose(cue);
        return;
      }
      const fullVideo = mode === "gemini" && sendAudio && canSendVideo(source.file) ? source.file : undefined;
      const samples = await sampleVideo(source.url, duration, mode !== "local" && !fullVideo, controller.signal);
      const base = localDraft(project, samples);
      let draft = base;
      if (mode !== "local") {
        try {
          const plan = await planEdit({ provider: mode, key, model: model || models[mode], brief, notes, fullVideo }, base, samples, controller.signal);
          draft = draftFromPlan(plan, base, duration);
          if (!draft.cues.some((cue) => cue.kind !== "still")) draft = base;
        } catch (cause) {
          if (controller.signal.aborted) return;
          setError(`${message(cause)} Local grade is ready.`);
        }
      }
      controller.signal.throwIfAborted();
      replace(draft);
      setSelectedId(undefined);
      setNotice(mode === "local" ? "Local grade applied." : draft === base ? "Local grade applied. Existing cues preserved." : `Draft ready. ${draft.cues.length} editable cues.`);
      const first = draft.cues.find((cue) => cue.kind === "title" || cue.kind === "diagram") ?? draft.cues.find((cue) => cue.kind === "zoom");
      if (first && draft !== base) {
        setSelectedId(first.id);
        seek(first.start + Math.min(0.65, (first.end - first.start) / 2));
      }
    } catch (cause) {
      if (!controller.signal.aborted) setError(message(cause));
    } finally {
      operation.current = null;
      setBusy(undefined);
    }
  }

  async function exportCut() {
    if (!source || !project || operation.current) return;
    const controller = new AbortController();
    operation.current = controller;
    video.current?.pause();
    setBusy("export");
    setError("");
    setNotice("");
    setProgress(0);
    try {
      const blob = await exportVideo(source.url, project, controller.signal, setProgress);
      controller.signal.throwIfAborted();
      download(blob, `${project.name.replace(/\.[^.]+$/, "")}-${project.aspect}.${blob.type.startsWith("video/mp4") ? "mp4" : "webm"}`);
      setNotice("Export downloaded.");
    } catch (cause) {
      if (!controller.signal.aborted) setError(message(cause));
    } finally {
      operation.current = null;
      setBusy(undefined);
    }
  }

  async function importProject(file?: File) {
    if (!file || !project || operation.current) return;
    const controller = new AbortController();
    operation.current = controller;
    setBusy("project");
    setNotice("");
    try {
      if (file.size > MAX_PROJECT_BYTES) throw new Error("This project file is too large.");
      const raw: unknown = JSON.parse(await file.text());
      const restored = restoreProject(raw, duration);
      await loadStills(restored, images.current);
      controller.signal.throwIfAborted();
      replace(restored);
      setSelectedId(undefined);
      setError("");
      setNotice("Project loaded onto the current source.");
      seek(restored.start);
    } catch (cause) {
      if (!controller.signal.aborted) setError(message(cause));
    } finally {
      operation.current = null;
      setBusy(undefined);
    }
  }

  const choose = (cue: Cue) => {
    setSelectedId(cue.id);
    seek(cue.start + Math.min(0.55, (cue.end - cue.start) / 2));
  };

  function markTime(point: "start" | "end") {
    if (!project) return;
    const time = video.current?.currentTime ?? clock;
    if (point === "start" && time < project.end - 0.15) update({ start: time });
    if (point === "end" && time > project.start + 0.15) update({ end: time });
  }

  if (!canEdit) return <main id="main" className={styles.studio}><p>Studio is available to creators.</p></main>;

  return (
    <main id="main" className={styles.studio}>
      <header className={styles.header}>
        <div>
          <h1>Editing studio</h1>
          <p>{source ? source.file.name : "Bring in a video to start editing."}</p>
        </div>
        <div className={styles.actions}>
          <label className={styles.fileButton}>{source ? "Replace video" : "Import video"}
            <input type="file" accept="video/*,.mkv" disabled={!!busy}
              onChange={(event) => { importVideo(event.target.files?.[0]); event.target.value = ""; }} />
          </label>
          <button className={styles.primary} type="button" disabled={!project || !!busy} onClick={() => void exportCut()}>Export video</button>
        </div>
      </header>

      {error && <p className={styles.error} role="alert">{error}</p>}
      {(busy || notice) && <div className={styles.status} role="status">
        <span>{busy === "draft" ? "Preparing the draft…" : busy === "export" ? `Exporting video · ${Math.round(progress * 100)}% · keep this tab visible`
          : busy === "image" ? "Adding still…" : busy === "project" ? "Opening project…" : notice}</span>
        {busy && <button type="button" onClick={() => { operation.current?.abort(); setNotice("Cancelled."); }}>Cancel</button>}
      </div>}

      <div className={styles.workspace}>
        <section className={styles.monitor} aria-label="Video preview">
          <div className={styles.monitorBar}>
            <span className={styles.mono}>Preview</span>
            <div className={styles.actions}>
              <button type="button" disabled={!project || !!busy} aria-pressed={project?.aspect === "wide"} onClick={() => update({ aspect: "wide" })}>16:9</button>
              <button type="button" disabled={!project || !!busy} aria-pressed={project?.aspect === "vertical"} onClick={() => update({ aspect: "vertical" })}>9:16</button>
              <button type="button" disabled={!project} aria-pressed={original} onClick={() => setOriginal(!original)}>Original</button>
            </div>
          </div>
          <div className={styles.stage}>
            {source && <video key={source.url} className="sr-only" ref={video} src={source.url} playsInline preload="auto"
              onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => setPlaying(false)}
              onLoadedMetadata={(event) => {
                const media = event.currentTarget;
                if (!Number.isFinite(media.duration) || media.duration < 0.15 || !media.videoWidth) {
                  setError("Choose a seekable video with a known duration.");
                  return;
                }
                setDuration(media.duration);
                const initial = emptyProject(source.file.name, media.duration);
                setHistory(initialHistory({ ...initial, aspect: media.videoHeight > media.videoWidth ? "vertical" : "wide" }));
              }} onError={() => { setHistory(undefined); setError("This video could not be opened. Try an MP4 or WebM file."); }} />}
            {project ? <canvas ref={canvas} width={size[0]} height={size[1]} aria-label="Composited preview" /> : (
              <div className={styles.empty}>
                <svg width="36" height="36" viewBox="0 0 36 36" fill="none" aria-hidden="true">
                  <rect x="3" y="8" width="30" height="20" rx="4" stroke="currentColor" />
                  <path d="m15 14 7 4-7 4v-8Z" fill="currentColor" />
                </svg>
                <p>{source && !error ? "Reading video…" : "Preview is empty"}</p>
              </div>
            )}
          </div>
          <div className={styles.transport}>
            <button type="button" disabled={!project || !!busy} onClick={() => void togglePlayback()}>{playing ? "Pause" : "Play"}</button>
            <button type="button" disabled={!project || !!busy} aria-label="Step backward" onClick={() => { video.current?.pause(); seek(clock - 1 / 30); }}>−</button>
            <button type="button" disabled={!project || !!busy} aria-label="Step forward" onClick={() => { video.current?.pause(); seek(clock + 1 / 30); }}>+</button>
            <output className={styles.mono}>{timecode(clock)} / {timecode(duration)}</output>
          </div>
        </section>

        <aside className={styles.inspector} aria-label="Editing controls">
          <form onSubmit={(event) => { event.preventDefault(); void makeDraft(); }} className={styles.panel}>
            <h2>Direction</h2>
            <label htmlFor="edit-provider">Planning mode</label>
            <select id="edit-provider" disabled={!!busy} value={mode} onChange={(event) => {
              setMode(event.target.value as DraftMode); setModel(""); setKey("");
            }}>
              <option value="local">Local grade</option><option value="gemini">Gemini</option><option value="openai">OpenAI</option>
            </select>
            {mode === "local" ? <p>Balance exposure and color from the footage. Choose a provider to generate a motion draft.</p> : <>
              <label htmlFor="edit-brief">Editing prompt</label>
              <textarea id="edit-brief" value={brief} maxLength={1500} rows={3} disabled={!!busy} placeholder="Make this video look polished."
                onChange={(event) => setBrief(event.target.value)} />
              <label htmlFor="edit-key">Provider API key</label>
              <input id="edit-key" type="password" autoComplete="off" maxLength={300} value={key} disabled={!!busy} onChange={(event) => setKey(event.target.value)} />
              <details className={styles.details}>
                <summary>Model and transcript</summary>
                <label htmlFor="edit-model">Model ID</label>
                <input id="edit-model" value={model} maxLength={100} disabled={!!busy}
                  placeholder={models[mode]} onChange={(event) => setModel(event.target.value)} />
                <label htmlFor="edit-notes">Transcript or notes</label>
                <textarea id="edit-notes" rows={3} maxLength={12000} disabled={!!busy} value={notes} onChange={(event) => setNotes(event.target.value)} />
              </details>
              {mode === "gemini" && source && canSendVideo(source.file) && <label className={styles.checkbox}>
                <input type="checkbox" disabled={!!busy} checked={sendAudio} onChange={(event) => setSendAudio(event.target.checked)} />
                Analyze video and audio directly
              </label>}
              <p>{mode === "gemini" && source && sendAudio && canSendVideo(source.file)
                ? "Sends this video and your direction directly to Gemini."
                : "Sends sampled frames, direction and any transcript directly to the selected provider."}
                {selected && " Cue revisions send the selected cue and text only."}</p>
            </>}
            <button type="submit" className={styles.primary} disabled={!project || !!busy}>{mode === "local" ? "Apply auto grade" : "Generate first draft"}</button>
            {mode !== "local" && selected && <button type="button" disabled={!!busy || !brief.trim()}
              onClick={() => void makeDraft(selected)}>Revise selected cue</button>}
          </form>

          {project && <section className={styles.panel} aria-label={selected ? "Selected cue" : "Color and framing"}>
            {selected ? <>
              <div className={styles.panelHeading}><h2>{selected.kind === "zoom" ? "Punch-in" : selected.kind === "still" ? "Still insert" : "Graphics cue"}</h2>
                <button type="button" onClick={() => setSelectedId(undefined)}>Color</button>
              </div>
              <CueEditor key={selected.id} cue={selected} duration={duration} disabled={!!busy}
                change={(change) => changeCue(selected, change)}
                remove={() => { update({ cues: project.cues.filter((cue) => cue.id !== selected.id) }); setSelectedId(undefined); }} />
            </> : <>
              <div className={styles.panelHeading}><h2>Color & framing</h2>
                <button type="button" disabled={!!busy} onClick={() => update({ grade: neutralGrade, center: 0.5 })}>Reset</button>
              </div>
              {gradeControls.map(({ title, name, min, max }) => <Slider key={name} title={title} min={min} max={max}
                value={project.grade[name]} disabled={!!busy} change={(value) => update({ grade: { ...project.grade, [name]: value } })} />)}
              {project.aspect === "vertical" && <Slider title="Horizontal crop" min={0} max={1} value={project.center}
                disabled={!!busy} change={(center) => update({ center })} />}
              <div className={styles.palette} aria-label="Graphics palette">
                {Object.entries(palettes).map(([name, color]) => <button type="button" key={name} disabled={!!busy}
                  aria-label={`${name} palette`} aria-pressed={project.palette === name}
                  onClick={() => update({ palette: name as Project["palette"] })} style={{ "--swatch": color } as React.CSSProperties} />)}
              </div>
            </>}
          </section>}
        </aside>

        <section className={styles.timeline} aria-label="Timeline">
          <div className={styles.timelineHeader}>
            <h2>Timeline</h2>
            <div className={styles.actions}>
              <button type="button" disabled={!history?.past.length || !!busy} onClick={() => moveHistory(false)}>Undo</button>
              <button type="button" disabled={!history?.future.length || !!busy} onClick={() => moveHistory(true)}>Redo</button>
              <button type="button" disabled={!project || !!busy} onClick={() => markTime("start")}>Mark in</button>
              <button type="button" disabled={!project || !!busy} onClick={() => markTime("end")}>Mark out</button>
            </div>
          </div>
          <label className="sr-only" htmlFor="edit-playhead">Seek timeline</label>
          <input id="edit-playhead" className={styles.seek} type="range" min={0} max={duration || 1} step={0.01}
            value={clock} disabled={!project || !!busy} onChange={(event) => { video.current?.pause(); seek(Number(event.target.value)); }} />
          <div className={styles.lanes}>
            <span>Source</span><div className={styles.lane}>
              {project && <div className={styles.clip} style={{ left: `${100 * project.start / duration}%`, width: `${100 * (project.end - project.start) / duration}%` }} title={project.name}>{project.name}</div>}
            </div>
            <span>Stills</span><Lane cues={project?.cues.filter((cue) => cue.kind === "still")} duration={duration} selected={selectedId} select={choose} disabled={!!busy} />
            <span>Graphics</span><Lane cues={project?.cues.filter((cue) => cue.kind === "title" || cue.kind === "diagram")} duration={duration} selected={selectedId} select={choose} disabled={!!busy} />
            <span>Motion</span><Lane cues={project?.cues.filter((cue) => cue.kind === "zoom")} duration={duration} selected={selectedId} select={choose} disabled={!!busy} />
          </div>
          <div className={styles.timelineFooter}>
            <div className={styles.actions}>
              {(["title", "diagram", "zoom"] as const).map((kind) => <button key={kind} type="button"
                disabled={!project || project.cues.length >= MAX_CUES || !!busy} onClick={() => addCue(kind)}>
                + {kind === "zoom" ? "Punch-in" : kind === "title" ? "Title" : "Diagram"}
              </button>)}
              <label className={styles.fileButton}>+ Still
                <input type="file" accept="image/jpeg,image/png,image/webp" disabled={!project || !!busy ||
                  project.cues.length >= MAX_CUES || project.cues.filter((cue) => cue.kind === "still").length >= MAX_STILLS}
                  onChange={(event) => { void addStill(event.target.files?.[0]); event.target.value = ""; }} />
              </label>
            </div>
            <div className={styles.actions}>
              <label className={styles.fileButton}>Open project
                <input type="file" accept=".json,application/json" disabled={!project || !!busy}
                  onChange={(event) => { void importProject(event.target.files?.[0]); event.target.value = ""; }} />
              </label>
              <button type="button" disabled={!project || !!busy} onClick={() => project && download(
                new Blob([JSON.stringify(project, null, 2)], { type: "application/json" }),
                `${project.name.replace(/\.[^.]+$/, "")}.zeno.json`,
              )}>Save project</button>
            </div>
          </div>
        </section>
      </div>
    </main>
  );
}

function Slider({ title, min, max, value, disabled, change }: {
  title: string; min: number; max: number; value: number; disabled: boolean; change: (value: number) => void;
}) {
  // Keep a drag as one undo step and still allow arrows and other keyboard range controls.
  const [draft, setDraft] = useState<number>();
  const [dragging, setDragging] = useState(false);
  const commit = () => {
    if (draft !== undefined && value !== draft) change(draft);
    setDraft(undefined);
    setDragging(false);
  };
  return <label className={styles.slider}>
    <span>{title} <output>{(draft ?? value).toFixed(2)}</output></span>
    <input type="range" min={min} max={max} value={draft ?? value} step={0.01} disabled={disabled}
      onPointerDown={() => setDragging(true)} onPointerUp={commit} onPointerCancel={commit} onBlur={commit}
      onChange={(event) => { const next = Number(event.target.value); if (dragging) setDraft(next); else change(next); }} />
  </label>;
}

function Lane({ cues, duration, selected, select, disabled }: {
  cues?: Cue[]; duration: number; selected?: string; select: (cue: Cue) => void; disabled: boolean;
}) {
  return <div className={styles.lane}>
    {duration > 0 && cues?.map((cue) => <button type="button" className={styles.cue} disabled={disabled} key={cue.id}
      style={{ left: `${100 * cue.start / duration}%`, width: `${100 * (cue.end - cue.start) / duration}%` }}
      aria-label={`${cueLabel(cue)} at ${timecode(cue.start)}`} aria-pressed={cue.id === selected}
      title={cueLabel(cue)} onClick={() => select(cue)}>{cueLabel(cue)}</button>)}
  </div>;
}

function CueEditor({ cue, duration, change, remove, disabled }: {
  cue: Cue; duration: number; disabled: boolean; change: (change: Partial<Cue>) => void; remove: () => void;
}) {
  return <>
    <div className={styles.split}>
      <label>Start (s)<input key={cue.start} type="number" min={0} max={duration} step={0.01} defaultValue={cue.start.toFixed(2)} disabled={disabled}
        onBlur={(event) => { if (event.target.value && Number(event.target.value) !== Number(cue.start.toFixed(2))) change({ start: Number(event.target.value) }); }} /></label>
      <label>End (s)<input key={cue.end} type="number" min={0} max={duration} step={0.01} defaultValue={cue.end.toFixed(2)} disabled={disabled}
        onBlur={(event) => { if (event.target.value && Number(event.target.value) !== Number(cue.end.toFixed(2))) change({ end: Number(event.target.value) }); }} /></label>
    </div>
    {cue.kind === "zoom" ? <Slider title="Zoom" min={1.01} max={1.25} value={cue.amount} disabled={disabled} change={(amount) => change({ amount })} /> : cue.kind !== "still" && <>
      <label>Title<input key={cue.title} type="text" maxLength={72} defaultValue={cue.title} disabled={disabled}
        onBlur={(event) => { if (event.target.value !== cue.title) change({ title: event.target.value }); }} /></label>
      {cue.kind === "diagram" && <>
        <label>Nodes (one per line)<textarea key={cue.labels.join("\n")} rows={4} maxLength={124} defaultValue={cue.labels.join("\n")} disabled={disabled}
          onBlur={(event) => { if (event.target.value !== cue.labels.join("\n")) change({ labels: event.target.value.split("\n") }); }} /></label>
        <label>Depth<select value={cue.style} disabled={disabled} onChange={(event) => change({ style: event.target.value as Cue["style"] })}>
          <option value="flat">Flat</option><option value="depth">Layered</option>
        </select></label>
        {cue.labels.map((label, index) => <label key={`beat-${index}`}>{label} onset (s after start)
          <input key={cue.beats[index]} type="number" step={0.01} min={0} max={cue.end - cue.start}
            defaultValue={cue.beats[index].toFixed(2)} disabled={disabled}
            onBlur={(event) => {
              if (event.target.value && Number(event.target.value) !== Number(cue.beats[index].toFixed(2))) {
                change({ beats: cue.beats.map((beat, current) => current === index ? Number(event.target.value) : beat) });
              }
            }} /></label>)}
      </>}
      <label>Position<select value={cue.position} disabled={disabled} onChange={(event) => change({ position: event.target.value as Cue["position"] })}>
        <option value="left">Left</option><option value="right">Right</option><option value="bottom">Bottom</option>
        <option value="top">Top</option>
      </select></label>
      <Slider title="Panel opacity" min={0.25} max={0.95} value={cue.opacity} disabled={disabled} change={(opacity) => change({ opacity })} />
    </>}
    <button type="button" disabled={disabled} onClick={remove}>Remove cue</button>
  </>;
}
