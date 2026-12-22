import { Drawing } from "@/components/art/Peep";
import { doodles } from "@/components/art/peeps";
import { faq } from "@/content/landing";
import { stroke } from "@/lib/sketch";

import s from "./Faq.module.css";

/** Questions, each a native disclosure: it opens with a click, Enter or Space, and works without script. */
export function Faq() {
  return (
    <section id={faq.id} className={s.faq} aria-labelledby="faq-title" data-scene="faq">
      <div className={`wrap ${s.grid}`}>
        <div className={s.side}>
          <div className="head">
            <h2 id="faq-title" data-reveal="lines">
              {faq.title}
            </h2>
          </div>
          <Drawing art={doodles.meditating} blend={false} className={s.doodle} />
        </div>
        <div className={s.list}>
          {faq.items.map((item, i) => {
            const across = stroke(
              [
                [2, 9],
                [14, 8],
                [26, 10],
              ],
              1000 + i,
              2.4,
            );
            const down = stroke(
              [
                [14, -3],
                [15, 9],
                [14, 21],
              ],
              1010 + i,
              2.4,
            );
            const rule = stroke(
              [
                [0, 5],
                [300, 6.5],
                [600, 4],
                [900, 6],
                [1200, 5],
              ],
              1020 + i,
              1.6,
            );
            return (
              <div key={item.q} className={s.row}>
                <details className={s.item}>
                  <summary className={s.q}>
                    <span>{item.q}</span>
                    <svg className={s.plus} viewBox="0 -4 28 28" aria-hidden="true" focusable="false">
                      <path d={across} />
                      <path d={down} />
                    </svg>
                  </summary>
                  <div className={s.a}>
                    <p>{item.a}</p>
                  </div>
                </details>
                {/* Outside the disclosure: everything inside it but the summary is hidden while it is shut. */}
                <svg className={s.rule} viewBox="0 0 1200 10" preserveAspectRatio="none" aria-hidden="true" focusable="false">
                  <path d={rule} />
                </svg>
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
