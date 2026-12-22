import { peeps } from "@/components/art/peeps";
import { hero } from "@/content/landing";
import { arrowhead, circle, pill, polygon, rect, shape, slice, stroke, tick } from "@/lib/sketch";

import s from "./HeroScene.module.css";

/*
 * The hero drawing, as one SVG 720 by 650 units. Everything in it is drawn by rough.js on the
 * server; the browser only receives paths.
 *
 * What is in the file is the end of the story, so it reads on its own (with reduced motion, or
 * before any script runs): the link copied, the plane at the end of its flight, the three people
 * watching. The page's CSS draws it in; then the hero scene in components/motion/scenes.ts plays
 * the story on a loop: recording (clock, voice, pieces floating up), stop, link, flight.
 *
 * Parts the loop moves carry data-h="…". The loop never animates an element that a CSS entrance
 * also animates (an animation's value would beat the loop's): each such part sits inside its own
 * entrance group.
 */

const W = 720;
const H = 650;

const win = { x: 20, y: 120, w: 500, h: 300 };
const bar = 38;
const bubble = { cx: 92, cy: 410, d: 150 };
const pillBox = { x: 190, y: 436, w: 300, h: 54 };
const tiles = [
  { x: 200, y: 532, w: 140, h: 108, tone: "sky", art: peeps["peep-57"] },
  { x: 370, y: 532, w: 140, h: 108, tone: "lilac", art: peeps["peep-10"] },
  { x: 540, y: 532, w: 140, h: 108, tone: "sage", art: peeps["peep-39"] },
] as const;

/** The plane's way from the pill to the people: out to the right, round, and back low over the tiles. */
const flight = "M496 463 C580 446 690 456 676 500 C664 536 590 516 520 514 C440 512 330 514 262 512";
/** Where the plane rests when nothing moves: the end of the flight, heading along its last curve. */
const planeRest = { x: 262, y: 512, angle: (Math.atan2(512 - 514, 262 - 330) * 180) / Math.PI };

/** The chunk path: from beside the window's top corner up into the cloud. Pieces rest along it, fading. */
const chunkFrom = { x: 532, y: 134 };
const chunkRun = { x: 66, y: -30 };
const chunkRest = [0.25, 0.55, 0.85];

const cloud = "M574 112 C546 112 540 80 566 74 C562 44 602 34 620 54 C632 26 684 28 688 60 C712 60 718 108 690 112 Z";

export function HeroScene() {
  const frame = rect(win.x, win.y, win.w, win.h, 101, { fill: "solid", width: 2.4 });
  const frameBoil = [102, 103].map((seed) => rect(win.x, win.y, win.w, win.h, seed, { width: 2.4 }).outline);
  const titleRule = stroke(
    [
      [win.x + 4, win.y + bar],
      [win.x + win.w / 2, win.y + bar + 1],
      [win.x + win.w - 4, win.y + bar - 1],
    ],
    104,
    1.8,
  );
  const dots = [0, 1, 2].map((i) => circle(win.x + 22 + i * 20, win.y + bar / 2, 11, 110 + i, { width: 1.6 }).outline);

  // The lesson on the board: three quarters of a pizza, and the sum.
  const pie = { cx: 172, cy: 282, d: 140 };
  const pieRim = circle(pie.cx, pie.cy, pie.d, 120, { width: 2.2 });
  const pieLeft = slice(pie.cx, pie.cy, pie.d - 6, 0, Math.PI * 1.5, 121, { fill: "hatch", gap: 6.5, weight: 2.2, angle: -50, width: 0.01 });
  const cuts = stroke(
    [
      [pie.cx, pie.cy - pie.d / 2],
      [pie.cx, pie.cy],
      [pie.cx + pie.d / 2, pie.cy],
    ],
    122,
    2,
  );
  // Under "0.75", which runs from about x 372 to 494 (the sum is set at 48 units from x 262).
  const underline = stroke(
    [
      [372, 305],
      [430, 308],
      [490, 302],
    ],
    123,
    2.6,
  );

  const ring = circle(bubble.cx, bubble.cy, bubble.d, 130, { fill: "solid", width: 2.6 });
  const ringBoil = [131, 132].map((seed) => circle(bubble.cx, bubble.cy, bubble.d, seed, { width: 2.6 }).outline);

  const pillShape = shape(pill(pillBox.x, pillBox.y, pillBox.w, pillBox.h), 140, { fill: "solid", width: 2.2, roughness: 0.9 });
  const stopKey = rect(436, 451, 26, 24, 141, { fill: "solid", width: 1.6, roughness: 0.7 });
  const tickMark = tick(214, 470, 16, 142, 3);
  const burst = [
    [449, 444, 452, 434],
    [466, 450, 474, 443],
    [470, 467, 480, 467],
  ].map(([x1, y1, x2, y2], i) =>
    stroke(
      [
        [x1!, y1!],
        [x2!, y2!],
      ],
      143 + i,
      2,
    ),
  );

  const cloudShape = shape(cloud, 150, { fill: "solid", width: 2.2 });
  const chunk = rect(-9, -9, 18, 18, 151, { fill: "solid", width: 1.6, roughness: 0.8 });

  const cloudNote = { x: 316, y: 64 };
  const cloudArrow = stroke(
    [
      [500, 58],
      [526, 52],
      [552, 66],
    ],
    160,
  );
  const cloudArrowHead = arrowhead([532, 54], [552, 66], 161);
  const viewersArrow = stroke(
    [
      [112, 590],
      [150, 604],
      [190, 594],
    ],
    162,
  );
  const viewersArrowHead = arrowhead([164, 604], [190, 594], 163);

  // A paper plane, nose at +x, centred on (0, 0): the wing, and the fold down its middle.
  const plane = polygon(
    [
      [22, 0],
      [-18, -15],
      [-8, 0],
      [-18, 13],
    ],
    170,
    { fill: "solid", width: 1.8, roughness: 0.6 },
  );
  const planeFold = stroke(
    [
      [22, 0],
      [-8, 0],
    ],
    171,
    1.6,
  );

  const frames = tiles.map((t, i) => rect(t.x, t.y, t.w, t.h, 180 + i, { fill: "solid", width: 2.2 }));
  const playRings = tiles.map((t, i) => circle(t.x + t.w - 24, t.y + 24, 32, 190 + i, { fill: "solid", width: 1.8 }));
  const playArrows = tiles.map((t, i) =>
    polygon(
      [
        [t.x + t.w - 29, t.y + 16],
        [t.x + t.w - 15, t.y + 24],
        [t.x + t.w - 29, t.y + 32],
      ],
      195 + i,
      { fill: "solid", width: 1.2, roughness: 0.4 },
    ),
  );
  const labels = tiles.map((t, i) => shape(pill(t.x + 10, t.y + t.h - 38, 64, 28), 200 + i, { fill: "solid", width: 1.6, roughness: 0.7 }));

  return (
    <div className={s.scene} role="img" aria-label={hero.scene.description} data-scene="hero">
      <svg viewBox={`0 0 ${W} ${H}`} className={s.svg} aria-hidden="true" focusable="false">
        <defs>
          <clipPath id="hero-bubble">
            <circle cx={bubble.cx} cy={bubble.cy} r={bubble.d / 2 - 4} />
          </clipPath>
          {tiles.map((t, i) => (
            <clipPath id={`hero-tile-${i}`} key={i}>
              <rect x={t.x + 3} y={t.y + 3} width={t.w - 6} height={t.h - 6} />
            </clipPath>
          ))}
          {/* The trail shows only where this (drawn-on) stroke has been. */}
          <mask id="hero-trail" maskUnits="userSpaceOnUse" x="0" y="0" width={W} height={H}>
            <path d={flight} className={s.trailMask} pathLength={1} data-h="trail" />
          </mask>
        </defs>

        {/* The cloud the recording goes up to, with a note. */}
        <g className={s.cloud}>
          <path d={cloudShape.fill} className={s.fillSheet} />
          <path d={cloudShape.outline} className={s.ink} pathLength={1} data-draw="" />
        </g>
        <g className={s.cloudNote}>
          <text x={cloudNote.x} y={cloudNote.y} className={s.hand} transform={`rotate(-4 ${cloudNote.x} ${cloudNote.y})`}>
            {hero.scene.cloud}
          </text>
          <path d={cloudArrow} className={s.inkThin} pathLength={1} data-draw="" />
          <path d={cloudArrowHead} className={s.inkThin} />
        </g>

        {/* Pieces of the recording on their way up. */}
        <g className={s.chunks}>
          {chunkRest.map((at, i) => (
            <g key={i} transform={`translate(${chunkFrom.x} ${chunkFrom.y})`}>
              <g
                data-h="chunk"
                data-dx={chunkRun.x}
                data-dy={chunkRun.y}
                transform={`translate(${(chunkRun.x * at).toFixed(1)} ${(chunkRun.y * at).toFixed(1)})`}
                opacity={(1.15 - at).toFixed(2)}
              >
                <path d={chunk.fill} className={s.fillSky} />
                <path d={chunk.outline} className={s.inkThin} />
              </g>
            </g>
          ))}
        </g>

        {/* The browser window being recorded. */}
        <g className={s.window}>
          <path d={frame.fill} className={s.fillSheet} />
          <g data-boil="">
            <path d={frame.outline} className={s.ink} pathLength={1} data-draw="" />
            {frameBoil.map((d, i) => (
              <path key={i} d={d} className={s.ink} />
            ))}
          </g>
          <path d={titleRule} className={s.inkThin} pathLength={1} data-draw="" />
          {dots.map((d, i) => (
            <path key={i} d={d} className={s.inkThin} />
          ))}
          <text x={win.x + 86} y={win.y + 25} className={s.tab}>
            {hero.scene.tab}
          </text>
        </g>

        {/* The lesson on it. */}
        <g className={s.lesson}>
          <path d={pieLeft.hatch} className={s.hatchButter} pathLength={1} data-draw="" />
          <path d={pieRim.outline} className={s.ink} pathLength={1} data-draw="" />
          <path d={cuts} className={s.inkThin} pathLength={1} data-draw="" />
          <text x={262} y={294} className={s.board}>
            {hero.scene.board}
          </text>
          <path d={underline} className={s.inkThick} pathLength={1} data-draw="" />
        </g>

        {/* The teacher, on camera, in the bubble drawn over the page. */}
        <g className={s.bubble}>
          <path d={ring.fill} className={s.fillButter} />
          <g clipPath="url(#hero-bubble)">
            <image
              href={peeps["peep-14"].src}
              x={bubble.cx - 75}
              y={bubble.cy - 80}
              width={150}
              height={202.5}
              className={s.blend}
              data-h="face"
            />
          </g>
          <g data-boil="">
            <path d={ring.outline} className={s.inkBold} />
            {ringBoil.map((d, i) => (
              <path key={i} d={d} className={s.inkBold} />
            ))}
          </g>
        </g>

        {/* The recorder's pill: recording, then the link. */}
        <g className={s.pill}>
          <path d={pillShape.fill} className={s.fillSheet} />
          <path d={pillShape.outline} className={s.ink} />

          <g data-h="rec" opacity="0">
            <circle cx={218} cy={463} r={7} className={s.recDot} />
            <text x={232} y={470} className={s.label}>
              {hero.scene.rec}
            </text>
            <text x={280} y={470} className={s.clock} data-h="clock">
              00:00
            </text>
            <g className={s.voice}>
              {[0, 1, 2, 3, 4].map((i) => (
                <rect key={i} x={352 + i * 12} y={451} width={5} height={24} rx={2.5} className={s.voiceBar} />
              ))}
            </g>
            <g data-h="stop">
              <path d={stopKey.fill} className={s.fillInk} />
              <path d={stopKey.outline} className={s.ink} />
            </g>
          </g>
          <g data-h="burst" opacity="0">
            {burst.map((d, i) => (
              <path key={i} d={d} className={s.inkThin} />
            ))}
          </g>

          <g data-h="link">
            <path d={tickMark} className={s.tick} pathLength={1} data-h="tick" />
            <text x={236} y={470} className={s.label}>
              {hero.scene.copied}
            </text>
            <text x={474} y={469} className={s.code} textAnchor="end">
              {hero.scene.code}
            </text>
          </g>
        </g>

        {/* The people watching. */}
        {tiles.map((t, i) => (
          <g key={i} className={s.tile} style={{ ["--i" as string]: i }}>
            <path d={frames[i]!.fill} className={s[`fill${t.tone[0]!.toUpperCase()}${t.tone.slice(1)}` as keyof typeof s]} />
            <g clipPath={`url(#hero-tile-${i})`}>
              <image href={t.art.src} x={t.x + t.w / 2 - 54} y={t.y + 8} width={108} height={145.8} className={s.blend} />
            </g>
            <path d={frames[i]!.outline} className={s.ink} />
            <path d={labels[i]!.fill} className={s.fillSheet} />
            <path d={labels[i]!.outline} className={s.inkThin} />
            <text x={t.x + 42} y={t.y + t.h - 18} className={s.quality} textAnchor="middle">
              {hero.scene.qualities[i]}
            </text>
            <g data-h="play">
              <path d={playRings[i]!.fill} className={s.fillSheet} />
              <path d={playRings[i]!.outline} className={s.inkThin} />
              <path d={playArrows[i]!.fill} className={s.fillInk} />
            </g>
          </g>
        ))}

        <g className={s.viewersNote}>
          <text x={22} y={550} className={s.hand}>
            <tspan x={22}>{hero.scene.viewers.split(" ").slice(0, 2).join(" ")}</tspan>
            <tspan x={22} dy={24}>
              {hero.scene.viewers.split(" ").slice(2).join(" ")}
            </tspan>
          </text>
          <path d={viewersArrow} className={s.inkThin} pathLength={1} data-draw="" />
          <path d={viewersArrowHead} className={s.inkThin} />
        </g>

        {/* The flight: a dotted trail and the plane. */}
        <g className={s.flight}>
          <path d={flight} className={s.trail} mask="url(#hero-trail)" />
          <path d={flight} className={s.route} data-h="route" />
          <g data-h="plane" transform={`translate(${planeRest.x} ${planeRest.y}) rotate(${planeRest.angle.toFixed(1)})`}>
            <path d={plane.fill} className={s.fillSheet} />
            <path d={plane.outline} className={s.inkThin} />
            <path d={planeFold} className={s.inkThin} />
          </g>
        </g>
      </svg>
    </div>
  );
}
