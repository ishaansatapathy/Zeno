import { Drawing } from "@/components/art/Peep";
import { standing } from "@/components/art/peeps";
import { closing, links } from "@/content/landing";
import { stroke } from "@/lib/sketch";

import s from "./Closing.module.css";

/** The tallest of the standing people, in drawing units: everyone is scaled against them. */
const TALLEST = Math.max(...standing.map((a) => a.height));

/** The last word, and everyone the link will reach, standing on a line along the bottom of the page. */
export function Closing() {
  const ground = stroke(
    [
      [0, 6],
      [260, 7.5],
      [520, 5],
      [780, 7],
      [1000, 6],
    ],
    900,
    2,
  );
  return (
    <section className={s.closing} aria-labelledby="closing-title" data-scene="closing">
      <div className={`wrap ${s.inner}`}>
        <h2 id="closing-title" className={s.title} data-reveal="lines">
          {closing.title}
        </h2>
        <p className={s.lead}>{closing.lead}</p>
        <a href={links.start} className="button">
          {closing.primary}
        </a>
      </div>
      <div className={s.crowd} aria-hidden="true">
        {standing.map((art, i) => (
          <div
            key={art.src}
            className={s.person}
            style={{ ["--h" as string]: (art.height / TALLEST).toFixed(3), ["--i" as string]: i }}
            data-close="person"
          >
            <Drawing art={art} blend={false} className={s.art} />
          </div>
        ))}
      </div>
      <svg className={s.ground} viewBox="0 0 1000 12" preserveAspectRatio="none" aria-hidden="true" focusable="false">
        <path d={ground} />
      </svg>
    </section>
  );
}
