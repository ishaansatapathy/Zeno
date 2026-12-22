import { Drawing } from "@/components/art/Peep";
import { doodles } from "@/components/art/peeps";
import { chores } from "@/content/landing";
import { arrowhead, stroke } from "@/lib/sketch";

import s from "./Chores.module.css";

/**
 * The chores that come after recording, crossed out one by one as the page scrolls past them (the
 * page's motion draws the strikes; without it they are simply there), and a note on why.
 */
export function Chores() {
  // The SVG is stretched to each chore's width, which stretches the round ends too: start and
  // finish a little inside, so the marker stops just past the word.
  const strikes = chores.items.map((_, i) =>
    stroke(
      [
        [3, 13 + (i % 2)],
        [50, 10 - (i % 3)],
        [97, 12],
      ],
      300 + i,
      2,
    ),
  );
  // From the note up to the crossed-out chores above it.
  const arrow = stroke(
    [
      [58, 50],
      [26, 42],
      [12, 8],
    ],
    310,
    2,
  );
  const tip = arrowhead([17, 26], [12, 8], 311, 10);
  return (
    <section className={s.chores} aria-labelledby="chores-title" data-scene="chores">
      <div className={`wrap ${s.grid}`}>
        <div className={s.text}>
          <h2 id="chores-title" className={s.lede}>
            {chores.before}
          </h2>
          <p className={s.list}>
            {chores.items.map((item, i) => (
              <span key={item}>
                <span className={s.chore}>
                  {item}
                  <svg className={s.strike} viewBox="0 0 100 24" preserveAspectRatio="none" aria-hidden="true" focusable="false">
                    <path d={strikes[i]} pathLength={1} data-strike="" />
                  </svg>
                </span>{" "}
              </span>
            ))}
          </p>
          <div className={s.note} data-note="">
            <svg className={s.noteArrow} viewBox="0 0 64 56" aria-hidden="true" focusable="false">
              <path d={arrow} />
              <path d={tip} />
            </svg>
            <p className="note">{chores.note}</p>
          </div>
        </div>
        <div className={s.side}>
          <div className={s.float} data-float="">
            <Drawing art={doodles.levitate} blend={false} className={s.doodle} />
          </div>
        </div>
      </div>
    </section>
  );
}
