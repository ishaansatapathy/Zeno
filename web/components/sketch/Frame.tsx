import type { CSSProperties, ReactNode } from "react";

import { box } from "@/lib/sketch";

import s from "./Frame.module.css";

/** The fills a frame can have. Colour lives inside frames only, never on type. */
export type Tone = "sheet" | "butter" | "sky" | "lilac" | "sage" | "blush";

type Props = {
  /** Size in drawing units. The frame scales to whatever box CSS gives it; keep that box this shape. */
  w: number;
  h: number;
  /** Which wobble: the same seed always draws the same box. */
  seed: number;
  tone: Tone;
  /** Draw the outline three times so it can "boil" (the page's CSS decides whether it does). */
  boil?: boolean;
  className?: string;
  style?: CSSProperties;
  children?: ReactNode;
};

/**
 * A hand-drawn box with a coloured fill and content inside it, like one frame of a storyboard.
 * The parts carry `data-part` (fill, inside, outline) so a page can animate them.
 */
export function Frame({ w, h, seed, tone, boil = false, className, style, children }: Props) {
  const { fill, outlines } = box(w, h, seed, boil ? 3 : 1);
  const viewBox = `0 0 ${w} ${h}`;
  return (
    <div className={className ? `${s.frame} ${className}` : s.frame} data-tone={tone} style={style}>
      <svg className={s.layer} data-part="fill" viewBox={viewBox} preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={fill} />
      </svg>
      <div className={s.inside} data-part="inside">
        {children}
      </div>
      <svg className={s.layer} data-part="outline" data-boil={boil ? "" : undefined} viewBox={viewBox} preserveAspectRatio="none" aria-hidden="true" focusable="false">
        {outlines.map((d, i) => (
          <path key={i} d={d} pathLength={1} />
        ))}
      </svg>
    </div>
  );
}
