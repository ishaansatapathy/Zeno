import type { Parts } from "@/lib/sketch";

import p from "./paint.module.css";

export type Paint = "sheet" | "paper" | "butter" | "sky" | "lilac" | "sage" | "blush" | "ink" | "rec";

type Props = {
  parts: Parts;
  /** What fills it, if it has a solid fill. */
  fill?: Paint;
  /** Pencil hatching instead of (or as well as) a fill. */
  hatch?: "butter" | "sky" | "lilac" | "pencil";
  /** Outline weight in drawing units. */
  width?: number;
  /** Give the outline pathLength=1 so it can be drawn on (the page's motion decides whether it is). */
  draw?: boolean;
  className?: string;
  /** Data attributes for the page's motion, set on the group. */
  data?: Record<`data-${string}`, string>;
};

/** One hand-drawn shape from lib/sketch, painted: fill, then hatching, then an ink outline. */
export function Shape({ parts, fill, hatch, width = 2.2, draw = false, className, data }: Props) {
  return (
    <g className={className} {...data}>
      {parts.fill && fill ? <path d={parts.fill} className={p[fill]} /> : null}
      {parts.hatch && hatch ? <path d={parts.hatch} className={`${p.hatch} ${p[`hatch-${hatch}`]}`} pathLength={draw ? 1 : undefined} data-line={draw ? "" : undefined} /> : null}
      <path d={parts.outline} className={p.line} style={{ strokeWidth: width }} pathLength={draw ? 1 : undefined} data-line={draw ? "" : undefined} />
    </g>
  );
}

/** A single stroke in ink (lib/sketch `stroke`, `arrowhead`, `tick`). */
export function Line({ d, width = 2, draw = false, className, data }: { d: string; width?: number; draw?: boolean; className?: string; data?: Record<`data-${string}`, string> }) {
  return (
    <path
      d={d}
      className={[p.line, className ?? ""].filter(Boolean).join(" ")}
      style={{ strokeWidth: width }}
      pathLength={draw ? 1 : undefined}
      data-line={draw ? "" : undefined}
      {...data}
    />
  );
}
