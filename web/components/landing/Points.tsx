import type { ReactNode } from "react";

import s from "./Points.module.css";

/**
 * The four points under a section's big drawing (live streaming, editing), each with a small
 * drawing of its own. The page's motion finds them by data-point and brings them in together.
 */
export function Points({ items, icon }: { items: readonly { title: string; text: string }[]; icon: (index: number) => ReactNode }) {
  return (
    <ul className={s.points}>
      {items.map((point, i) => (
        <li key={point.title} className={s.point} data-point="">
          <span className={s.icon}>{icon(i)}</span>
          <h3>{point.title}</h3>
          <p>{point.text}</p>
        </li>
      ))}
    </ul>
  );
}
