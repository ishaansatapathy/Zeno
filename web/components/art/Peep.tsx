import type { StaticImageData } from "next/image";

import s from "./Peep.module.css";

type Props = {
  art: StaticImageData;
  className?: string;
  /** Above the fold: fetch it first instead of waiting for it to scroll into view. */
  priority?: boolean;
  /**
   * Multiply onto what is behind, so the drawing's white takes the colour of the frame it sits in.
   * Off for drawings whose light parts are already see-through (the doodles).
   */
  blend?: boolean;
  /** Extra data attributes for the page's motion (data-*). */
  data?: Record<`data-${string}`, string>;
};

/**
 * One of the hand-drawn people. Always decorative here (alt is empty): whatever the drawing says is
 * said in words by the section around it.
 */
export function Drawing({ art, className, priority = false, blend = true, data }: Props) {
  const classes = [s.drawing, blend ? s.blend : "", className ?? ""].filter(Boolean).join(" ");
  return (
    <img
      src={art.src}
      width={art.width}
      height={art.height}
      alt=""
      className={classes}
      loading={priority ? "eager" : "lazy"}
      fetchPriority={priority ? "high" : undefined}
      decoding="async"
      draggable={false}
      {...data}
    />
  );
}
