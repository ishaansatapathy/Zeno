import { stroke } from "@/lib/sketch";

import s from "./AuthShell.module.css";

/** The pencil line between the Google button and the email form, with "or" in its gap. */
export function OrDivider({ seed = 31 }: { seed?: number }) {
  const left = stroke(
    [
      [2, 6],
      [70, 4.5],
      [138, 6.5],
    ],
    seed,
    1.6,
  );
  const right = stroke(
    [
      [2, 5],
      [70, 6.5],
      [138, 4.5],
    ],
    seed + 1,
    1.6,
  );
  return (
    <div className={s.or}>
      <svg viewBox="0 0 140 11" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={left} />
      </svg>
      <span>or with your email</span>
      <svg viewBox="0 0 140 11" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={right} />
      </svg>
    </div>
  );
}
