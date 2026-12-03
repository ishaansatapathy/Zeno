import { autoGrade, clamp, MAX_IMAGE_LENGTH, outputSize, type Project } from "./project";
import { renderFrame } from "./render";

function mediaEvent(video: HTMLVideoElement, type: string, signal: AbortSignal) {
  return new Promise<void>((resolve, reject) => {
    signal.throwIfAborted();
    const done = (error?: unknown) => {
      clearTimeout(timeout);
      video.removeEventListener(type, ready);
      video.removeEventListener("error", failed);
      signal.removeEventListener("abort", abort);
      if (error) reject(error); else resolve();
    };
    const ready = () => done();
    const failed = () => done(new Error("This video codec could not be decoded by the browser."));
    const abort = () => done(signal.reason);
    const timeout = setTimeout(() => done(new Error("Timed out while reading the video.")), 12_000);
    video.addEventListener(type, ready, { once: true });
    video.addEventListener("error", failed, { once: true });
    signal.addEventListener("abort", abort, { once: true });
  });
}

const unload = (video: HTMLVideoElement) => {
  video.pause();
  video.removeAttribute("src");
  video.load();
};

export type Sample = { time: number; image?: string; luma: number; spread: number; chroma: number; tint: number };

export async function sampleVideo(url: string, duration: number, includeImages: boolean, signal: AbortSignal) {
  const video = document.createElement("video");
  video.preload = "auto";
  video.muted = true;
  video.playsInline = true;
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) throw new Error("Canvas is unavailable in this browser.");
  try {
    const loaded = mediaEvent(video, "loadeddata", signal);
    video.src = url;
    await loaded;
    canvas.width = includeImages ? 448 : 112;
    canvas.height = Math.max(1, Math.min(672, Math.round(canvas.width * video.videoHeight / video.videoWidth)));
    const count = Math.min(includeImages ? 10 : 7, Math.max(3, Math.ceil(duration / 1.4)));
    const samples: Sample[] = [];
    for (let index = 0; index < count; index += 1) {
      signal.throwIfAborted();
      const time = duration * (0.05 + 0.9 * index / (count - 1));
      if (Math.abs(video.currentTime - time) > 0.001) {
        const sought = mediaEvent(video, "seeked", signal);
        video.currentTime = time;
        await sought;
      }
      ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
      let luma = 0, squares = 0, chroma = 0, tint = 0, pixels = 0;
      for (let offset = 0; offset < data.length; offset += 20) {
        const r = data[offset] / 255, g = data[offset + 1] / 255, b = data[offset + 2] / 255;
        const y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if (y < 0.02 || y > 0.985) continue;
        luma += y;
        squares += y * y;
        chroma += Math.max(r, g, b) - Math.min(r, g, b);
        tint += r - b;
        pixels += 1;
      }
      if (pixels) luma /= pixels;
      samples.push({
        time, image: includeImages ? canvas.toDataURL("image/jpeg", 0.72) : undefined,
        luma: pixels ? luma : 0.46,
        spread: pixels ? Math.sqrt(Math.max(0, squares / pixels - luma * luma)) : 0.19,
        chroma: pixels ? chroma / pixels : 0.16,
        tint: pixels ? tint / pixels : 0,
      });
    }
    return samples;
  } finally {
    unload(video);
  }
}

export function localDraft(project: Project, samples: Sample[]) {
  const grade = autoGrade(samples);
  return { ...project, grade };
}

export function download(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}

export async function importStill(file: File) {
  if (!/^image\/(jpeg|png|webp)$/.test(file.type) || file.size > 12 * 1024 * 1024) {
    throw new Error("Choose a JPEG, PNG or WebP image up to 12 MB.");
  }
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    const scale = Math.min(1, 1080 / Math.max(bitmap.width, bitmap.height));
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const ctx = canvas.getContext("2d", { alpha: false });
    if (!ctx) throw new Error("Canvas is unavailable in this browser.");
    ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    for (const quality of [0.82, 0.68, 0.5, 0.3]) {
      const data = canvas.toDataURL("image/jpeg", quality);
      if (data.length <= MAX_IMAGE_LENGTH) return data;
    }
    throw new Error("The still is too detailed to fit. Try a smaller image.");
  } finally {
    bitmap.close();
  }
}

export async function loadStills(project: Project, previous?: ReadonlyMap<string, HTMLImageElement>) {
  const entries = new Set(project.cues.flatMap((cue) => cue.image ? [cue.image] : []));
  const ready = await Promise.all(Array.from(entries, async (data) => {
    const cached = previous?.get(data);
    if (cached) return [data, cached] as const;
    const image = new Image();
    image.src = data;
    await image.decode();
    return [data, image] as const;
  }));
  return new Map(ready);
}

const formats = [
  "video/mp4;codecs=avc1.42001f,mp4a.40.2",
  "video/webm;codecs=vp8,opus",
  "video/webm",
];

export async function exportVideo(
  url: string,
  project: Project,
  signal: AbortSignal,
  progress: (value: number) => void,
) {
  if (typeof MediaRecorder === "undefined" || !HTMLCanvasElement.prototype.captureStream) {
    throw new Error("Local export needs a browser with canvas recording support.");
  }
  const format = formats.find((type) => MediaRecorder.isTypeSupported(type));
  if (!format) throw new Error("This browser does not offer a supported export format.");
  if (document.hidden) throw new Error("Open this tab before starting the export.");

  const video = document.createElement("video");
  video.preload = "auto";
  video.playsInline = true;
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = outputSize(project.aspect);
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) throw new Error("Canvas is unavailable in this browser.");
  const audio = new AudioContext();
  const destination = audio.createMediaStreamDestination();
  const source = audio.createMediaElementSource(video);
  source.connect(destination);
  const visual = canvas.captureStream(30);
  const stream = new MediaStream([...visual.getTracks(), ...destination.stream.getTracks()]);
  try {
    // Resume while we still have the user gesture.
    await audio.resume();
    const images = await loadStills(project);
    const loaded = mediaEvent(video, "loadeddata", signal);
    video.src = url;
    await loaded;
    if (project.start > 0) {
      const sought = mediaEvent(video, "seeked", signal);
      video.currentTime = project.start;
      await sought;
    }
    renderFrame(ctx, video, project, false, images);

    const recorder = new MediaRecorder(stream, { mimeType: format, videoBitsPerSecond: 3_000_000, audioBitsPerSecond: 128_000 });
    const chunks: Blob[] = [];
    const budget = 512 * 1024 * 1024;
    const blob = await new Promise<Blob>((resolve, reject) => {
      signal.throwIfAborted();
      let total = 0;
      let frame = 0;
      let lastProgressAt = 0;
      let lastMediaTime = video.currentTime;
      let lastMediaAdvanceAt = performance.now();
      let failure: unknown;
      let stopRequested = false;
      const cleanup = () => {
        cancelAnimationFrame(frame);
        video.removeEventListener("error", decodeError);
        document.removeEventListener("visibilitychange", visibility);
        signal.removeEventListener("abort", abort);
      };
      const stop = (error?: unknown) => {
        if (stopRequested) return;
        stopRequested = true;
        failure = error;
        video.pause();
        cleanup();
        if (recorder.state !== "inactive") recorder.stop();
        else reject(error ?? new Error("The browser stopped recording."));
      };
      const visibility = () => { if (document.hidden) stop(new Error("Keep Studio visible while exporting.")); };
      const abort = () => stop(signal.reason);
      const decodeError = () => stop(new Error("Decoding failed during export."));
      recorder.onerror = () => stop(new Error("The browser encoder stopped."));
      recorder.ondataavailable = ({ data }) => {
        total += data.size;
        if (total > budget) {
          failure = new Error("Export exceeded this browser’s 512 MB limit. Trim the range and try again.");
          stop(failure);
        } else if (data.size) chunks.push(data);
      };
      recorder.onstop = () => {
        cleanup();
        if (failure || !chunks.length) reject(failure ?? new Error("The encoder returned an empty video."));
        else resolve(new Blob(chunks, { type: recorder.mimeType }));
      };
      const draw = (now: number) => {
        if (video.currentTime >= project.end || video.ended) return stop();
        if (video.currentTime > lastMediaTime) {
          lastMediaTime = video.currentTime;
          lastMediaAdvanceAt = now;
        } else if (now - lastMediaAdvanceAt > 12_000) {
          return stop(new Error("The source stopped advancing during export."));
        }
        renderFrame(ctx, video, project, false, images);
        if (now - lastProgressAt > 125) {
          lastProgressAt = now;
          progress(clamp((video.currentTime - project.start) / (project.end - project.start), 0, 1));
        }
        frame = requestAnimationFrame(draw);
      };
      signal.addEventListener("abort", abort, { once: true });
      video.addEventListener("error", decodeError, { once: true });
      document.addEventListener("visibilitychange", visibility);
      try {
        recorder.start(1000);
        void video.play().then(() => {
          if (!stopRequested) frame = requestAnimationFrame(draw);
        }, stop);
      } catch (error) {
        stop(error);
      }
    });
    return blob;
  } finally {
    unload(video);
    source.disconnect();
    stream.getTracks().forEach((track) => track.stop());
    await audio.close();
  }
}
