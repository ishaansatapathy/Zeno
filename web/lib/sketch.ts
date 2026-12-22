// Hand-drawn shapes for the site's frames, diagrams and props, made with rough.js when the page is
// rendered on the server. Every shape has a fixed seed, so the same page always draws the same wobble
// and no randomness (and no rough.js) reaches the browser.

import rough from "roughjs";
import type { Drawable } from "roughjs/bin/core";

const gen = rough.generator();

/** Rounds every number in a path to a tenth of a unit: plenty for shapes a few hundred units wide. */
export function tidy(d: string): string {
  return d.replace(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/gi, (n) => {
    const v = Math.round(Number(n) * 10) / 10;
    return Object.is(v, -0) ? "0" : String(v);
  });
}

export type Box = {
  /** The filled area, slightly irregular, inside the outline. */
  fill: string;
  /**
   * The outline, drawn once per variant. Variants are the same box drawn again with another seed;
   * shown in turn they make the line "boil", as in hand-drawn animation.
   */
  outlines: string[];
};

/** Line weight and wobble shared by every frame. */
const pen = { roughness: 1.15, bowing: 0.9, strokeWidth: 2.2 } as const;

/** A box `w` by `h` units, drawn just inside those bounds so its wobble is not clipped. */
export function box(w: number, h: number, seed: number, variants = 1): Box {
  const inset = 2;
  const draw = (s: number) =>
    gen.toPaths(gen.rectangle(inset, inset, w - inset * 2, h - inset * 2, { ...pen, seed: s, fill: "#000", fillStyle: "solid" }));
  const first = draw(seed);
  const fill = first.find((p) => p.fill && p.fill !== "none");
  const outline = (paths: ReturnType<typeof draw>) => tidy(paths.filter((p) => p.stroke !== "none").map((p) => p.d).join(" "));
  if (!fill) throw new Error("rough.js returned no fill");
  const outlines = [outline(first)];
  for (let i = 1; i < variants; i++) outlines.push(outline(draw(seed + i * 97)));
  return { fill: tidy(fill.d), outlines };
}

/** A single hand-drawn stroke through the points, as one path (so it can be drawn on from start to end). */
export function stroke(points: readonly (readonly [number, number])[], seed: number, width = 1.8): string {
  const paths = gen.toPaths(
    gen.curve(points.map(([x, y]) => [x, y]), { roughness: 0.9, bowing: 1.2, strokeWidth: width, seed, disableMultiStroke: true }),
  );
  return tidy(paths.map((p) => p.d).join(" "));
}

/** An open arrowhead at `tip`, pointing along the direction from `from` to `tip`. */
export function arrowhead(from: readonly [number, number], tip: readonly [number, number], seed: number, size = 9): string {
  const angle = Math.atan2(tip[1] - from[1], tip[0] - from[0]);
  const wing = (turn: number): [number, number] => [tip[0] - size * Math.cos(angle + turn), tip[1] - size * Math.sin(angle + turn)];
  const left = wing(0.5);
  const right = wing(-0.5);
  const paths = gen.toPaths(gen.linearPath([left, [tip[0], tip[1]], right], { roughness: 0.6, strokeWidth: 1.8, seed, disableMultiStroke: true }));
  return tidy(paths.map((p) => p.d).join(" "));
}

/*
 * Shapes in parts. rough.js returns one list of paths per shape: the solid fill, the outline and,
 * for a pencil-shaded fill, the hatching. Each kind is given its own marker colour here and sorted
 * back out by it, so a page can paint (and animate) the three separately.
 */

const OUTLINE = "#000001";
const HATCH = "#000002";
const SOLID = "#000003";

export type Fill = "none" | "solid" | "hatch";

export type Pen = {
  /** How much the line wanders. 0 is a ruler; 1 to 1.5 is a confident hand; 2.5 is a scribble. */
  roughness?: number;
  bowing?: number;
  /** Stroke width the outline is drawn with (the page may override it in CSS). */
  width?: number;
  fill?: Fill;
  /** Hatching: the gap between lines, their angle in degrees and their weight. */
  gap?: number;
  angle?: number;
  weight?: number;
  /** Draw each line once instead of twice (rough.js doubles lines by default). */
  single?: boolean;
};

export type Parts = {
  /** The solid fill, if the shape has one; empty otherwise. */
  fill: string;
  /** The outline: always present. */
  outline: string;
  /** Pencil hatching inside the shape, if it has any; empty otherwise. */
  hatch: string;
};

function options(seed: number, p: Pen) {
  const fill = p.fill ?? "none";
  return {
    seed,
    roughness: p.roughness ?? 1.1,
    bowing: p.bowing ?? 0.9,
    strokeWidth: p.width ?? 2,
    stroke: OUTLINE,
    fill: fill === "solid" ? SOLID : fill === "hatch" ? HATCH : undefined,
    fillStyle: fill === "hatch" ? "hachure" : "solid",
    hachureGap: p.gap ?? 7,
    hachureAngle: p.angle ?? -41,
    fillWeight: p.weight ?? 1.4,
    disableMultiStroke: p.single ?? false,
    disableMultiStrokeFill: true,
    preserveVertices: false,
  };
}

function parts(d: Drawable): Parts {
  const paths = gen.toPaths(d);
  const join = (keep: (p: (typeof paths)[number]) => boolean) => tidy(paths.filter(keep).map((p) => p.d).join(" "));
  return {
    fill: join((p) => p.fill === SOLID),
    outline: join((p) => p.stroke === OUTLINE),
    hatch: join((p) => p.stroke === HATCH),
  };
}

export const rect = (x: number, y: number, w: number, h: number, seed: number, p: Pen = {}) => parts(gen.rectangle(x, y, w, h, options(seed, p)));

/** A circle centred on (cx, cy) with diameter `d`. */
export const circle = (cx: number, cy: number, d: number, seed: number, p: Pen = {}) => parts(gen.circle(cx, cy, d, options(seed, p)));

export const ellipse = (cx: number, cy: number, w: number, h: number, seed: number, p: Pen = {}) => parts(gen.ellipse(cx, cy, w, h, options(seed, p)));

/** A slice of an ellipse from angle `start` to `stop` (radians, clockwise from three o'clock), closed through the centre. */
export const slice = (cx: number, cy: number, d: number, start: number, stop: number, seed: number, p: Pen = {}) =>
  parts(gen.arc(cx, cy, d, d, start, stop, true, options(seed, p)));

export const line = (x1: number, y1: number, x2: number, y2: number, seed: number, p: Pen = {}) => parts(gen.line(x1, y1, x2, y2, options(seed, p)));

export const polygon = (points: readonly (readonly [number, number])[], seed: number, p: Pen = {}) =>
  parts(gen.polygon(points.map(([x, y]) => [x, y]), options(seed, p)));

/** Any SVG path (arcs and curves included), redrawn by hand. */
export const shape = (d: string, seed: number, p: Pen = {}) => parts(gen.path(d, options(seed, p)));

/** A tick mark whose corner is at (x, y), `size` units tall: one stroke, drawn from the short arm. */
export function tick(x: number, y: number, size: number, seed: number, width = 2.6): string {
  return stroke(
    [
      [x - size * 0.42, y - size * 0.42],
      [x, y],
      [x + size * 0.7, y - size],
    ],
    seed,
    width,
  );
}

/** A pill (a rectangle with fully round ends) as an SVG path, ready for `shape()`. */
export function pill(x: number, y: number, w: number, h: number): string {
  const r = h / 2;
  return `M${x + r} ${y} H${x + w - r} A${r} ${r} 0 0 1 ${x + w - r} ${y + h} H${x + r} A${r} ${r} 0 0 1 ${x + r} ${y} Z`;
}
