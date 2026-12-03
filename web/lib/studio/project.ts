export const palettes = {
  slate: "#a9c5ff",
  ember: "#ffc185",
  jade: "#8bdfc0",
} as const;

export type Palette = keyof typeof palettes;
export type Aspect = "wide" | "vertical";
export type Grade = { exposure: number; contrast: number; saturation: number; warmth: number };
export type Cue = {
  id: string;
  kind: "title" | "diagram" | "zoom" | "still";
  start: number;
  end: number;
  title: string;
  labels: string[];
  beats: number[];
  style: "flat" | "depth";
  position: "left" | "right" | "top" | "bottom";
  opacity: number;
  amount: number;
  image?: string;
};
export type Project = {
  version: 1;
  name: string;
  start: number;
  end: number;
  aspect: Aspect;
  palette: Palette;
  grade: Grade;
  center: number;
  cues: Cue[];
};

export const MAX_CUES = 30;
export const MAX_STILLS = 8;
export const MAX_IMAGE_LENGTH = 180_000;
export const MAX_PROJECT_BYTES = 1_600_000;
const MIN_CUE = 0.15;
export const neutralGrade: Grade = { exposure: 0, contrast: 1, saturation: 1, warmth: 0 };
export const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
const object = (value: unknown): Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value) ? value as Record<string, unknown> : {};
const number = (value: unknown, min: number, max: number, fallback: number) =>
  typeof value === "number" && Number.isFinite(value) ? clamp(value, min, max) : fallback;
const word = (value: unknown, length: number) =>
  typeof value === "string" ? value.replace(/\s+/g, " ").trim().slice(0, length) : "";

export function cleanGrade(value: unknown): Grade {
  const raw = object(value);
  return {
    exposure: number(raw.exposure, -0.35, 0.35, 0),
    contrast: number(raw.contrast, 0.8, 1.3, 1),
    saturation: number(raw.saturation, 0.65, 1.4, 1),
    warmth: number(raw.warmth, -0.3, 0.3, 0),
  };
}

export function normalizeCue(value: unknown, duration: number, id: string): Cue | null {
  const raw = object(value);
  if (raw.kind !== "title" && raw.kind !== "diagram" && raw.kind !== "zoom" && raw.kind !== "still") return null;
  const start = number(raw.start, 0, duration, 0);
  const end = number(raw.end, 0, duration, Math.min(duration, start + 3));
  if (end - start < MIN_CUE) return null;
  const title = word(raw.title, 72);
  const labels = raw.kind === "diagram" && Array.isArray(raw.labels)
    ? raw.labels.slice(0, 4).map((label) => word(label, 30)).filter(Boolean) : [];
  if ((raw.kind === "title" && !title) || (raw.kind === "diagram" && labels.length < 2)) return null;
  const image = raw.kind === "still" && typeof raw.image === "string" && raw.image.length <= MAX_IMAGE_LENGTH
    && /^data:image\/jpeg;base64,[A-Za-z0-9+/]+={0,2}$/.test(raw.image) ? raw.image : undefined;
  if (raw.kind === "still" && !image) return null;
  const requested = Array.isArray(raw.beats) ? raw.beats : [];
  const beats = labels.map((_, index) => number(
    requested[index], 0, Math.max(0, end - start - 0.12), index * (end - start) / (labels.length + 0.4),
  )).sort((a, b) => a - b);
  return {
    id,
    kind: raw.kind,
    start,
    end,
    title,
    labels,
    beats,
    style: raw.style === "depth" ? "depth" : "flat",
    position: raw.position === "left" || raw.position === "top" || raw.position === "bottom" ? raw.position : "right",
    opacity: number(raw.opacity, 0.25, 0.95, 0.7),
    amount: number(raw.amount, 1.01, 1.25, 1.08),
    ...(image && { image }),
  };
}

export function draftFromPlan(raw: unknown, base: Project, duration: number): Project {
  const plan = object(raw);
  const proposed = Array.isArray(plan.cues)
    ? plan.cues.slice(0, MAX_CUES).map((cue, index) => normalizeCue(cue, duration, `draft-${index}`))
      .filter((cue): cue is Cue => cue !== null && cue.kind !== "still" && cue.start >= base.start && cue.end <= base.end)
    : [];

  // Give a sparse, readable first draft even when the model schedules many overlapping effects.
  const lanes = { zoom: -1, graphic: -1 };
  const cues = proposed.sort((a, b) => a.start - b.start).filter((cue) => {
    const lane = cue.kind === "zoom" ? "zoom" : "graphic";
    if (lanes[lane] > cue.start) return false;
    lanes[lane] = cue.end;
    return true;
  });
  const palette = plan.palette;
  const stills = base.cues.filter((cue) => cue.kind === "still");
  return { ...base, cues: [...stills, ...cues.slice(0, MAX_CUES - stills.length)], palette: palette === "ember" || palette === "jade" || palette === "slate" ? palette : base.palette };
}

export function reviseCue(raw: unknown, project: Project, selected: Cue, duration: number): Project {
  const candidates = object(raw).cues;
  const patch = Array.isArray(candidates) && candidates.length === 1 ? object(candidates[0]) : {};
  if (!Object.keys(patch).length) throw new Error("The provider did not return a cue revision.");
  const revised = normalizeCue({ ...selected, ...patch, kind: selected.kind, image: selected.image }, duration, selected.id);
  if (!revised || revised.start < project.start || revised.end > project.end) {
    throw new Error("The revised cue would fall outside the edit or has invalid content.");
  }
  return { ...project, cues: project.cues.map((cue) => cue.id === selected.id ? revised : cue) };
}

export function autoGrade(samples: { luma: number; spread: number; chroma: number; tint: number }[]): Grade {
  if (!samples.length) return neutralGrade;
  const average = (key: keyof typeof samples[number]) => samples.reduce((sum, sample) => sum + sample[key], 0) / samples.length;
  const chroma = average("chroma");
  return cleanGrade({
    exposure: clamp((0.46 - average("luma")) * 0.66, -0.18, 0.23),
    contrast: clamp(1 + (0.19 - average("spread")) * 0.65, 0.94, 1.1),
    saturation: chroma < 0.018 ? 1 : clamp(1 + (0.16 - chroma) * 0.38, 0.94, 1.055),
    warmth: clamp(-average("tint") * 0.24, -0.028, 0.028),
  });
}

export function emptyProject(name: string, duration: number): Project {
  return { version: 1, name, start: 0, end: duration, aspect: "wide", palette: "slate", grade: neutralGrade, center: 0.5, cues: [] };
}

export function restoreProject(value: unknown, duration: number): Project {
  const raw = object(value);
  const name = word(raw.name, 180);
  if (raw.version !== 1 || !name || !Array.isArray(raw.cues) || raw.cues.length > MAX_CUES) {
    throw new Error("Choose a Zeno Studio project file.");
  }
  const start = number(raw.start, 0, duration, 0);
  const end = number(raw.end, 0, duration, duration);
  if (end - start < MIN_CUE) throw new Error("This project has an invalid playback range.");
  const base = emptyProject(name, duration);
  const cues = raw.cues.map((cue, index) => normalizeCue(cue, duration, `restored-${index}`))
    .filter((cue): cue is Cue => cue !== null);
  if (cues.filter((cue) => cue.kind === "still").length > MAX_STILLS) throw new Error("This project has too many stills.");
  return {
    ...base,
    start,
    end,
    grade: cleanGrade(raw.grade),
    center: number(raw.center, 0, 1, 0.5),
    aspect: raw.aspect === "vertical" ? "vertical" : "wide",
    palette: raw.palette === "ember" || raw.palette === "jade" ? raw.palette : "slate",
    cues,
  };
}

export const outputSize = (aspect: Aspect) => aspect === "wide" ? [1280, 720] as const : [720, 1280] as const;

export function timecode(seconds: number) {
  const millis = Math.round(Math.max(0, seconds) * 1000);
  const hours = Math.floor(millis / 3_600_000);
  const minutes = Math.floor(millis / 60_000) % 60;
  const remainder = Math.floor(millis / 10) % 6000 / 100;
  return `${hours ? `${hours}:` : ""}${String(minutes).padStart(2, "0")}:${remainder.toFixed(2).padStart(5, "0")}`;
}
