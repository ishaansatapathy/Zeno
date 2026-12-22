import type { ReactNode } from "react";

import { box } from "@/lib/sketch";

import type { Tone } from "./Frame";
import s from "./Sheet.module.css";

type Props = {
  /** Which wobble: the same seed always draws the same panel. */
  seed: number;
  tone?: Tone;
  /**
   * The shape the panel is drawn at, in drawing units. It stretches to whatever its content needs
   * (the line keeps its weight), so give it roughly the shape it will have, or the wobble skews.
   */
  w?: number;
  h?: number;
  as?: "div" | "section" | "article" | "aside" | "li";
  className?: string;
  children: ReactNode;
  /** For a section: the id of its heading. */
  labelledBy?: string;
  id?: string;
};

/**
 * A hand-drawn panel that grows with its content: a sheet of lighter paper laid on the board, with
 * an ink outline. Unlike a Frame (a storyboard panel of a fixed shape), what is inside sets the size.
 * Drawn on the server like every other shape.
 */
export function Sheet({ seed, tone = "sheet", w = 600, h = 480, as: Tag = "div", className, children, labelledBy, id }: Props) {
  const { fill, outlines } = box(w, h, seed);
  const viewBox = `0 0 ${w} ${h}`;
  return (
    <Tag className={className ? `${s.sheet} ${className}` : s.sheet} data-tone={tone} aria-labelledby={labelledBy} id={id}>
      <svg className={s.layer} viewBox={viewBox} preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path className={s.fill} d={fill} />
        <path className={s.line} d={outlines[0]} />
      </svg>
      <div className={s.body}>{children}</div>
    </Tag>
  );
}
