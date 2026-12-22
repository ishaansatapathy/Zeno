import { hero, links, live } from "@/content/landing";
import { arrowhead, stroke } from "@/lib/sketch";

import { HeroScene } from "./HeroScene";
import s from "./Hero.module.css";

export function Hero() {
  const arrowLine = stroke(
    [
      [2, 12],
      [22, 8],
      [44, 13],
    ],
    7,
    2,
  );
  const arrowTip = arrowhead([34, 10], [44, 13], 8, 8);
  // A light going live, with signal both ways: the badge on the note about live streaming.
  const waves = [
    [
      [13, 12],
      [9.5, 20],
      [13, 28],
    ],
    [
      [27, 12],
      [30.5, 20],
      [27, 28],
    ],
    [
      [7, 6],
      [1.5, 20],
      [7, 34],
    ],
    [
      [33, 6],
      [38.5, 20],
      [33, 34],
    ],
  ].map((points, i) => stroke(points as [number, number][], 31 + i, 2));
  return (
    <section className={s.hero} aria-labelledby="hero-title">
      <div className={`wrap ${s.grid}`}>
        <div className={s.copy}>
          <h1 id="hero-title" className={s.title}>
            {hero.title.map((line, i) => (
              <span key={line}>
                <span className={s.line} style={{ ["--i" as string]: i }}>
                  <span className={s.ink}>{line}</span>
                </span>
                {i < hero.title.length - 1 ? " " : null}
              </span>
            ))}
          </h1>
          <p className={s.lead}>{hero.lead}</p>
          <div className={s.actions}>
            <a href={links.start} className="button">
              {hero.primary}
            </a>
            <a href="#how" className={s.secondary}>
              {hero.secondary}
              <svg viewBox="0 0 48 22" className={s.arrow} aria-hidden="true" focusable="false">
                <path d={arrowLine} />
                <path d={arrowTip} />
              </svg>
            </a>
          </div>
          <a href={`#${live.id}`} className={s.liveNote}>
            <svg viewBox="0 0 40 40" className={s.liveNoteIcon} aria-hidden="true" focusable="false">
              {waves.map((d, i) => (
                <path key={i} d={d} className={i < 2 ? s.waveNear : s.waveFar} />
              ))}
              <circle cx={20} cy={20} r={4.5} className={s.liveNoteLight} />
            </svg>
            <span className={s.liveNoteTitle}>{hero.live.title}</span>
            <span className={s.liveNoteText}>{hero.live.text}</span>
            <span className={s.liveNotePill} aria-hidden="true">
              {hero.live.pill}
            </span>
          </a>
        </div>
        <HeroScene />
      </div>
    </section>
  );
}
