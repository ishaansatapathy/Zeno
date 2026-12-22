import { Frame, type Tone } from "@/components/sketch/Frame";
import { how } from "@/content/landing";
import { arrowhead, circle, stroke } from "@/lib/sketch";

import { PickDrawing, StopDrawing, TalkDrawing, WatchDrawing } from "./HowDrawings";
import s from "./HowItWorks.module.css";

const drawings = [PickDrawing, TalkDrawing, StopDrawing, WatchDrawing];
const tones: Tone[] = ["butter", "sky", "lilac", "sage"];

/**
 * Four storyboard frames. On a wide screen with motion, the section holds still while the frames
 * slide past (motion/scenes.ts, "how"); otherwise they simply stack. The steps are a sequence, so
 * they are an ordered list, numbered.
 */
export function HowItWorks() {
  return (
    <section id={how.id} className={s.how} aria-labelledby="how-title" data-scene="how">
      <div className={`wrap ${s.top}`}>
        <div className="head">
          <h2 id="how-title" data-reveal="lines">
            {how.title}
          </h2>
          <p>{how.lead}</p>
        </div>
      </div>
      <div className={s.viewport}>
        <ol className={s.track} data-how="track">
          {how.steps.map((step, i) => {
            const Drawing = drawings[i]!;
            const ring = circle(22, 22, 38, 520 + i, { width: 2 });
            const link = stroke(
              [
                [4, 30],
                [40, 18 + (i % 2) * 10],
                [76, 26],
              ],
              530 + i,
              2.2,
            );
            const tip = arrowhead([62, 24], [76, 26], 540 + i, 11);
            return (
              <li key={step.title} className={s.panel} data-how="panel">
                <Frame w={400} h={300} seed={500 + i} tone={tones[i]!} className={s.frame}>
                  <Drawing />
                </Frame>
                <div className={s.caption}>
                  <span className={s.number} aria-hidden="true">
                    <svg viewBox="0 0 44 44" focusable="false">
                      <path d={ring.outline} />
                    </svg>
                    {i + 1}
                  </span>
                  <h3>{step.title}</h3>
                  <p>{step.text}</p>
                </div>
                {i < how.steps.length - 1 ? (
                  <svg className={s.link} viewBox="0 0 80 48" aria-hidden="true" focusable="false" data-how="link">
                    <path d={link} pathLength={1} />
                    <path d={tip} />
                  </svg>
                ) : null}
              </li>
            );
          })}
        </ol>
      </div>
    </section>
  );
}
