import { Drawing } from "@/components/art/Peep";
import { doodles } from "@/components/art/peeps";
import { measured } from "@/content/landing";
import { rect, tick } from "@/lib/sketch";

import s from "./Measured.module.css";

/**
 * The numbers, chalked on a dark board and ticked off one by one. Each is measured; where, is in
 * content/landing.ts next to it.
 */
export function Measured() {
  return (
    <section className={s.board} aria-labelledby="measured-title" data-scene="measured">
      <div className={s.runner} aria-hidden="true" data-m="runner">
        <Drawing art={doodles.sprintingChalk} blend={false} className={s.runnerArt} />
      </div>
      <div className="wrap">
        <div className={`head ${s.head}`}>
          <h2 id="measured-title" data-reveal="lines">
            {measured.title}
          </h2>
          <p>{measured.lead}</p>
        </div>
        <ul className={s.list}>
          {measured.items.map((item, i) => {
            const box = rect(4, 4, 40, 40, 800 + i, { width: 2.2, roughness: 1.4 });
            const mark = tick(20, 32, 30, 810 + i, 3.4);
            return (
              <li key={item.value} className={s.item} data-m="item">
                <svg className={s.box} viewBox="0 0 48 48" aria-hidden="true" focusable="false">
                  <path d={box.outline} />
                  <path d={mark} className={s.tick} pathLength={1} data-m="tick" />
                </svg>
                <p className={s.value}>{item.value}</p>
                <p className={s.text}>{item.text}</p>
              </li>
            );
          })}
        </ul>
      </div>
    </section>
  );
}
