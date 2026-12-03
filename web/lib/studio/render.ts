import { clamp, palettes, type Cue, type Project } from "./project";

const ease = (t: number) => {
  const x = clamp(t, 0, 1);
  return x * x * (3 - 2 * x);
};

function envelope(cue: Cue, time: number, transition: number) {
  const ramp = Math.min(transition, (cue.end - cue.start) / 3);
  return ease(Math.min(time - cue.start, cue.end - time) / ramp);
}

function box(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}

function text(ctx: CanvasRenderingContext2D, content: string, maxWidth: number, maxLines = 2) {
  const lines: string[] = [];
  let line = "";
  for (const word of content.split(" ")) {
    const candidate = line ? `${line} ${word}` : word;
    if (line && ctx.measureText(candidate).width > maxWidth) {
      lines.push(line);
      line = word;
    } else line = candidate;
  }
  if (line) lines.push(line);
  if (lines.length > maxLines) lines.splice(maxLines - 1, lines.length, `${lines[maxLines - 1]}…`);
  return lines;
}

function overlay(ctx: CanvasRenderingContext2D, cue: Cue, color: string, time: number, w: number, h: number) {
  const tall = h > w;
  const unit = Math.min(w, h) / 720 * (tall ? 1.38 : 1.12);
  const pad = 24 * unit;
  const centered = cue.position === "top" || cue.position === "bottom";
  const width = Math.round(w * (tall ? 0.9 : centered ? 0.58 : 0.37));
  const height = (cue.kind === "title" ? 100 : 87 + cue.labels.length * 52) * unit;
  const x = tall || centered ? (w - width) / 2 : cue.position === "left" ? pad : w - width - pad;
  const y = cue.position === "top" ? pad : (cue.position === "bottom" || tall) ? h - height - pad : (h - height) * 0.56;
  const show = envelope(cue, time, 0.42);

  ctx.save();
  ctx.translate(x, y + (1 - show) * 12 * unit);
  ctx.globalAlpha = show * cue.opacity;
  const panel = ctx.createLinearGradient(0, 0, width, height);
  panel.addColorStop(0, "#171d2d");
  panel.addColorStop(1, "#0a0e18");
  ctx.fillStyle = panel;
  box(ctx, 0, 0, width, height, 18 * unit);
  ctx.fill();
  ctx.globalAlpha = show * 0.55;
  ctx.strokeStyle = color;
  ctx.lineWidth = unit;
  ctx.stroke();

  ctx.globalAlpha = show;
  ctx.fillStyle = color;
  ctx.fillRect(pad, 19 * unit, 24 * unit, 2 * unit);
  ctx.fillStyle = "#f6f7fb";
  ctx.font = `600 ${(cue.kind === "title" ? 23 : 21) * unit}px system-ui, sans-serif`;
  ctx.textBaseline = "middle";
  text(ctx, cue.title || "Flow", width - 2 * pad).forEach((line, index) =>
    ctx.fillText(line, pad, (42 + index * 25) * unit, width - 2 * pad));

  const step = (cue.end - cue.start) / (cue.labels.length + 0.4);
  for (const [index, label] of cue.labels.entries()) {
    const phase = ease((time - cue.start - cue.beats[index]) / Math.min(0.42, step));
    if (phase <= 0) continue;
    const row = (82 + index * 52) * unit;
    const mid = row + 17 * unit;
    const axis = pad + 6 * unit;
    const inset = pad + 25 * unit;
    ctx.globalAlpha = show * phase;
    ctx.strokeStyle = color;
    ctx.fillStyle = color;
    if (index) {
      const prev = mid - 52 * unit;
      const tip = prev + (6 + 37 * phase) * unit;
      ctx.beginPath();
      ctx.moveTo(axis, prev + 6 * unit);
      ctx.lineTo(axis, tip);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(axis - 3 * unit, tip - 4 * unit);
      ctx.lineTo(axis, tip);
      ctx.lineTo(axis + 3 * unit, tip - 4 * unit);
      ctx.stroke();
    }
    ctx.beginPath();
    ctx.arc(axis, mid, 4 * unit, 0, Math.PI * 2);
    ctx.fill();
    const cardWidth = width - inset - pad - 5 * unit;
    if (cue.style === "depth") {
      const depth = (5 + 4 * (1 - phase)) * unit;
      const right = inset + cardWidth;
      const base = row + 34 * unit;
      ctx.fillStyle = "#37496d";
      ctx.beginPath();
      ctx.moveTo(inset, row);
      ctx.lineTo(inset + depth, row - depth);
      ctx.lineTo(right + depth, row - depth);
      ctx.lineTo(right, row);
      ctx.closePath();
      ctx.fill();
      ctx.fillStyle = "#304467";
      ctx.beginPath();
      ctx.moveTo(right, row);
      ctx.lineTo(right + depth, row - depth);
      ctx.lineTo(right + depth, base - depth);
      ctx.lineTo(right, base);
      ctx.closePath();
      ctx.fill();
    }
    ctx.fillStyle = "#222c43";
    box(ctx, inset, row, cardWidth, 34 * unit, cue.style === "depth" ? 0 : 7 * unit);
    ctx.fill();
    ctx.font = `500 ${16 * unit}px system-ui, sans-serif`;
    ctx.fillStyle = "#f1f5ff";
    ctx.fillText(label, inset + 10 * unit, mid, cardWidth - 20 * unit);
  }
  ctx.restore();
}

/** Preview and export use the same compositing instructions at the same source time. */
export function renderFrame(
  ctx: CanvasRenderingContext2D,
  video: HTMLVideoElement,
  project: Project,
  original = false,
  images?: ReadonlyMap<string, HTMLImageElement>,
) {
  const { width: w, height: h } = ctx.canvas;
  const time = video.currentTime;
  ctx.fillStyle = "#090b10";
  ctx.fillRect(0, 0, w, h);
  if (video.readyState < 2 || !video.videoWidth) return;
  const active = original ? [] : project.cues.filter((cue) => time >= cue.start && time < cue.end);
  const zoom = active.reduce((scale, cue) => cue.kind === "zoom"
    ? Math.max(scale, 1 + (cue.amount - 1) * envelope(cue, time, 0.65)) : scale, 1);
  const tall = h > w;
  const sourceTall = video.videoHeight > video.videoWidth;
  const fit = tall && !sourceTall ? Math.max : Math.min;
  const scale = fit(w / video.videoWidth, h / video.videoHeight) * zoom;
  const vw = video.videoWidth * scale;
  const vh = video.videoHeight * scale;
  const x = vw > w ? (w - vw) * project.center : (w - vw) / 2;
  const y = (h - vh) / 2;
  const grade = project.grade;

  ctx.save();
  if (!original) ctx.filter = `brightness(${2 ** grade.exposure}) contrast(${grade.contrast}) saturate(${grade.saturation})`;
  ctx.drawImage(video, x, y, vw, vh);
  ctx.filter = "none";
  if (!original && grade.warmth !== 0) {
    ctx.globalCompositeOperation = "soft-light";
    ctx.globalAlpha = Math.abs(grade.warmth);
    ctx.fillStyle = grade.warmth > 0 ? "#ffb575" : "#80b9ff";
    ctx.fillRect(x, y, vw, vh);
  }
  ctx.restore();
  const still = active.filter((cue) => cue.kind === "still").sort((a, b) => b.start - a.start)[0];
  const image = still?.image ? images?.get(still.image) : undefined;
  if (still && image) {
    const scale = Math.min(w / image.naturalWidth, h / image.naturalHeight);
    const width = image.naturalWidth * scale, height = image.naturalHeight * scale;
    ctx.save();
    ctx.globalAlpha = envelope(still, time, 0.22);
    ctx.fillStyle = "#090b10";
    ctx.fillRect(0, 0, w, h);
    ctx.drawImage(image, (w - width) / 2, (h - height) / 2, width, height);
    ctx.restore();
  }
  // Manual cues can intersect. Later starts take priority when graphics share a position.
  for (const position of ["left", "right", "top", "bottom"] as const) {
    if (tall && position !== "bottom") continue;
    const graphic = active.filter((cue) => (cue.kind === "title" || cue.kind === "diagram") && (tall || cue.position === position))
      .reduce<Cue | undefined>((latest, cue) => !latest || cue.start >= latest.start ? cue : latest, undefined);
    if (graphic) overlay(ctx, graphic, palettes[project.palette], time, w, h);
  }
}
