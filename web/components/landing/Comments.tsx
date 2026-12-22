import { Drawing } from "@/components/art/Peep";
import { peeps } from "@/components/art/peeps";
import { Frame } from "@/components/sketch/Frame";
import { Line, Shape } from "@/components/sketch/Shape";
import { comments } from "@/content/landing";
import { circle, polygon, slice, stroke } from "@/lib/sketch";

import s from "./Comments.module.css";

/* The player is drawn 640 by 440 units; its timeline runs from x 112 to x 600 at y 398. */
const T0 = 112;
const T1 = 600;
const TY = 398;
const pinX = (at: number) => T0 + ((T1 - T0) * at) / comments.total;

/**
 * A recording with its conversation beside it, each comment pinned to its moment on the timeline.
 * With motion, the playhead runs as the page scrolls and each comment pops up as the playhead
 * reaches its pin (motion/scenes.ts, "comments"); without it, the playhead is at the end and every
 * comment shows.
 */
export function Comments() {
  const pie = slice(196, 186, 150, 0, Math.PI * 1.5, 701, { fill: "hatch", gap: 7, weight: 2.2, angle: -50, width: 0.01 });
  const rim = circle(196, 186, 156, 702, { width: 2.4 });
  const cuts = stroke(
    [
      [196, 108],
      [196, 186],
      [274, 186],
    ],
    703,
    2,
  );
  const bar = stroke(
    [
      [T0, TY],
      [(T0 + T1) / 2, TY + 1],
      [T1, TY],
    ],
    704,
    3,
  );
  const play = polygon(
    [
      [40, 384],
      [62, 398],
      [40, 412],
    ],
    705,
    { fill: "solid", width: 1.4, roughness: 0.4 },
  );
  const pins = comments.thread.map((c, i) => circle(pinX(c.at), TY, 16, 710 + i, { fill: "solid", width: 1.8 }));
  const head = circle(0, 0, 22, 720, { fill: "solid", width: 2.2 });
  const divider = stroke(
    [
      [20, 352],
      [320, 354],
      [620, 351],
    ],
    721,
    1.6,
  );
  return (
    <section className={s.band} aria-labelledby="comments-title" data-scene="comments">
      <div className={`wrap ${s.grid}`}>
        <div className="head">
          <h2 id="comments-title" data-reveal="lines">
            {comments.title}
          </h2>
          <p>{comments.lead}</p>
        </div>
        <div className={s.player} data-c="player">
          <Frame w={640} h={440} seed={700} tone="sheet" className={s.frame}>
            <svg viewBox="0 0 640 440" className={s.screen} aria-hidden="true" focusable="false">
              <text x={24} y={40} className={s.title}>
                {comments.player.title}
              </text>
              <path d={pie.hatch} className={s.hatch} />
              <Line d={rim.outline} width={2.4} />
              <Line d={cuts} width={2} />
              <text x={316} y={204} className={s.board}>
                ¾ = 0.75
              </text>
              <Line d={divider} width={1.6} />
              <Shape parts={play} fill="ink" width={1.4} />
              <Line d={bar} width={3} className={s.track} />
              <path d={`M${T0} ${TY} H${T1}`} className={s.progress} pathLength={1} data-c="progress" />
              {pins.map((pin, i) => (
                <g key={i} data-c="pin" data-at={comments.thread[i]!.at}>
                  <Shape parts={pin} fill="butter" width={1.8} />
                </g>
              ))}
              <g transform={`translate(${T1} ${TY})`}>
                <g data-c="head" data-span={T1 - T0}>
                  <Shape parts={head} fill="ink" width={2.2} />
                </g>
              </g>
              <text x={T1} y={TY - 22} className={s.time} textAnchor="end" data-c="time" data-total={comments.total}>
                {comments.player.length} / {comments.player.length}
              </text>
            </svg>
          </Frame>
          <ol className={s.thread}>
            {comments.thread.map((c) => (
              <li key={c.time} className={c.name ? s.bubble : `${s.bubble} ${s.reaction}`} data-c="bubble" data-at={c.at}>
                {c.peep ? (
                  <span className={s.avatar} aria-hidden="true">
                    <Drawing art={peeps[c.peep as keyof typeof peeps]} className={s.avatarPeep} />
                  </span>
                ) : null}
                <span className={s.words}>
                  {c.name ? <span className={s.name}>{c.name}</span> : null}
                  <span className={s.text}>
                    <span className="visually-hidden">At {c.time}: </span>
                    {c.name ? (
                      c.text
                    ) : (
                      <span role="img" aria-label="Two claps">
                        {c.text}
                      </span>
                    )}
                  </span>
                </span>
                <span className={s.at} aria-hidden="true">
                  {c.time}
                </span>
              </li>
            ))}
          </ol>
        </div>
      </div>
    </section>
  );
}
