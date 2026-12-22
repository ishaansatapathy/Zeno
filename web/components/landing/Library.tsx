import { peeps, type PeepName } from "@/components/art/peeps";
import { Line, type Paint, Shape } from "@/components/sketch/Shape";
import paint from "@/components/sketch/paint.module.css";
import { library } from "@/content/landing";
import { arrowhead, circle, pill, polygon, type Pen, rect, shape, stroke } from "@/lib/sketch";

import s from "./Library.module.css";

/*
 * The rest of Zeno, a frame each: the desktop studio (with a phone joining as a camera), meetings
 * (a call, recording, saved to the library) and courses (a course with its lessons locked until
 * bought). Each drawing is 320 by 200 units on a frame of its colour; the page's motion fills the
 * frame, draws the lines and brings the people in as each card arrives (data-lib="…").
 */

const pen: Pen = { roughness: 1.1, width: 2.2, fill: "solid" };
const neat: Pen = { roughness: 0.7, width: 1.8, fill: "solid" };

/** A rectangle with round corners, as a path for `shape()`. */
function rounded(x: number, y: number, w: number, h: number, r: number) {
  return `M${x + r} ${y} H${x + w - r} A${r} ${r} 0 0 1 ${x + w} ${y + r} V${y + h - r} A${r} ${r} 0 0 1 ${x + w - r} ${y + h} H${x + r} A${r} ${r} 0 0 1 ${x} ${y + h - r} V${y + r} A${r} ${r} 0 0 1 ${x + r} ${y} Z`;
}

/** A small play mark, pointing right, centred on (x, y). */
function play(x: number, y: number, size: number, seed: number) {
  return polygon(
    [
      [x - size * 0.45, y - size * 0.55],
      [x + size * 0.55, y],
      [x - size * 0.45, y + size * 0.55],
    ],
    seed,
    { roughness: 0.3, width: 1, fill: "solid" },
  );
}

/** A person in a frame: their colour, the drawing multiplied onto it, and the frame's outline. */
function Face({ x, y, w, h, tone, peep, seed, id }: { x: number; y: number; w: number; h: number; tone: Paint; peep: PeepName; seed: number; id: string }) {
  const tile = rect(x, y, w, h, seed, neat);
  // Sized to the tile's height, so a call shows head and shoulders (a bust is 240 by 324).
  const size = h * 1.05;
  return (
    <g data-lib="pop">
      <defs>
        <clipPath id={id}>
          <rect x={x + 2} y={y + 2} width={w - 4} height={h - 4} />
        </clipPath>
      </defs>
      <path d={tile.fill} className={paint[tone]} />
      <g clipPath={`url(#${id})`}>
        <image href={peeps[peep].src} x={x + w / 2 - size / 2} y={y + 3} width={size} height={size * 1.35} className={s.blend} />
      </g>
      <path d={tile.outline} className={paint.line} style={{ strokeWidth: 1.8 }} />
    </g>
  );
}

/** The desktop studio, with a phone scanning in as its camera. */
function Studio() {
  const monitor = rect(22, 22, 176, 112, 2001, pen);
  const stand = stroke(
    [
      [110, 134],
      [109, 152],
    ],
    2002,
    2.2,
  );
  const foot = stroke(
    [
      [78, 155],
      [142, 154],
    ],
    2003,
    2.2,
  );
  const bubble = circle(66, 94, 58, 2004, { ...neat, width: 2 });
  const words = [50, 66, 82].map((y, i) =>
    stroke(
      [
        [108, y],
        [146, y + (i % 2 ? 1 : -0.6)],
        [182 - i * 14, y],
      ],
      2005 + i,
      i ? 1.8 : 3,
    ),
  );
  const phone = shape(rounded(232, 36, 62, 116, 10), 2010, pen);
  // A code on the phone's screen: three finder squares and a scatter of modules, always the same.
  const finders = (
    [
      [242, 50],
      [272, 50],
      [242, 80],
    ] as const
  ).map(([x, y], i) => ({ x, y, outline: rect(x, y, 12, 12, 2011 + i, { roughness: 0.4, width: 1.6 }).outline }));
  const modules = [
    [258, 52],
    [262, 60],
    [258, 68],
    [274, 68],
    [266, 74],
    [258, 82],
    [270, 84],
    [278, 80],
    [262, 88],
    [276, 90],
  ];
  const signal = stroke(
    [
      [226, 64],
      [214, 44],
      [200, 36],
    ],
    2020,
    2,
  );
  const tip = arrowhead([210, 40], [200, 36], 2021, 9);
  return (
    <>
      <defs>
        <clipPath id="lib-bubble">
          <circle cx={66} cy={94} r={25} />
        </clipPath>
      </defs>
      <Line d={stand} draw width={2.2} />
      <Line d={foot} draw width={2.2} />
      <Shape parts={monitor} fill="sheet" draw width={2.2} />
      {words.map((d, i) => (
        <Line key={i} d={d} draw width={i ? 1.8 : 3} />
      ))}
      <g data-lib="pop">
        <path d={bubble.fill} className={paint.butter} />
        <g clipPath="url(#lib-bubble)">
          <image href={peeps["peep-14"].src} x={37} y={63} width={58} height={78.3} className={s.blend} />
        </g>
        <path d={bubble.outline} className={paint.line} style={{ strokeWidth: 2 }} />
      </g>
      <Shape parts={phone} fill="sheet" draw width={2.2} />
      <g data-lib="pop">
        {finders.map((f, i) => (
          <g key={i}>
            <path d={f.outline} className={paint.line} style={{ strokeWidth: 1.6 }} />
            <rect x={f.x + 4} y={f.y + 4} width={4} height={4} className={paint.ink} />
          </g>
        ))}
        {modules.map(([x, y], i) => (
          <rect key={i} x={x} y={y} width={4} height={4} className={paint.ink} />
        ))}
      </g>
      <Line d={signal} draw width={2} />
      <Line d={tip} draw width={2} />
      <text x={263} y={172} fontSize={14} className={`${s.text} ${s.soft}`} textAnchor="middle">
        {library.studio.scan}
      </text>
    </>
  );
}

/** A call of four, recording; it lands in the library. */
function Meetings() {
  const tiles: readonly { x: number; y: number; tone: Paint; peep: PeepName }[] = [
    { x: 20, y: 22, tone: "butter", peep: "peep-57" },
    { x: 122, y: 22, tone: "sky", peep: "peep-10" },
    { x: 20, y: 90, tone: "blush", peep: "peep-39" },
    { x: 122, y: 90, tone: "sage", peep: "peep-1" },
  ];
  const rec = shape(pill(232, 22, 68, 26), 2101, neat);
  const arrow = stroke(
    [
      [226, 92],
      [246, 100],
      [258, 116],
    ],
    2102,
    2,
  );
  const tip = arrowhead([254, 108], [258, 116], 2103, 9);
  const shelf = [0, 1, 2].map((i) => rect(240 + i * 6, 124 - i * 6, 54, 36, 2104 + i, { ...neat, width: 1.8 }));
  // On the front card of the pile.
  const mark = play(267, 142, 12, 2108);
  return (
    <>
      {tiles.map((t, i) => (
        <Face key={i} x={t.x} y={t.y} w={96} h={62} tone={t.tone} peep={t.peep} seed={2110 + i} id={`lib-call-${i}`} />
      ))}
      <g data-lib="pop">
        <Shape parts={rec} fill="sheet" width={1.8} />
        <circle cx={248} cy={35} r={5.5} className={s.recDot} />
        <text x={259} y={40} fontSize={14} className={`${s.text} ${s.strong}`}>
          {library.meeting.rec}
        </text>
      </g>
      <Line d={arrow} draw width={2} />
      <Line d={tip} draw width={2} />
      <g data-lib="pop">
        {shelf
          .slice()
          .reverse()
          .map((card, i) => (
            <Shape key={i} parts={card} fill={i === 2 ? "sheet" : "paper"} width={1.8} />
          ))}
        <Shape parts={mark} fill="ink" width={1} />
      </g>
      <text x={20} y={180} fontSize={14} className={`${s.text} ${s.soft}`}>
        {library.meeting.saved}
      </text>
    </>
  );
}

/** A course: its lessons, locked until it is bought. */
function Courses() {
  const page = rect(20, 16, 280, 168, 2201, pen);
  const rows = library.course.lessons.map((_, i) => 66 + i * 26);
  const locks = rows.map((y, i) => ({
    body: rect(270, y - 6, 16, 12, 2210 + i, { roughness: 0.5, width: 1.6, fill: "solid" }),
    loop: stroke(
      [
        [273, y - 6],
        [273, y - 11],
        [278, y - 14],
        [283, y - 11],
        [283, y - 6],
      ],
      2220 + i,
      1.6,
    ),
  }));
  const marks = rows.map((y, i) => play(44, y, 11, 2230 + i));
  const buy = shape(pill(38, 144, 136, 28), 2240, neat);
  return (
    <>
      <Shape parts={page} fill="sheet" draw width={2.2} />
      <text x={38} y={46} fontSize={21} className={`${s.text} ${s.strong}`}>
        {library.course.title}
      </text>
      {library.course.lessons.map((name, i) => (
        <g key={name} data-lib="row">
          <Shape parts={marks[i]!} fill="ink" width={1} />
          <text x={58} y={rows[i]! + 5} fontSize={14} className={s.text}>
            {name}
          </text>
          <Shape parts={locks[i]!.body} fill="butter" width={1.6} />
          <Line d={locks[i]!.loop} width={1.6} />
        </g>
      ))}
      <g data-lib="pop">
        <Shape parts={buy} fill="ink" width={1.8} />
        <text x={106} y={163} fontSize={14} className={`${s.text} ${s.strong} ${s.onInk}`} textAnchor="middle">
          {library.course.buy}
        </text>
      </g>
    </>
  );
}

const cards = [
  { Drawing: Studio, tone: "sky" },
  { Drawing: Meetings, tone: "lilac" },
  { Drawing: Courses, tone: "sage" },
] as const;

export function Library() {
  return (
    <section id={library.id} className={s.library} aria-labelledby="library-title" data-scene="library">
      <div className="wrap">
        <div className={`head ${s.head}`}>
          <h2 id="library-title" data-reveal="lines">
            {library.title}
          </h2>
          <p>{library.lead}</p>
        </div>
        <ul className={s.grid}>
          {library.items.map((item, i) => {
            const { Drawing, tone } = cards[i]!;
            const frame = rect(4, 4, 312, 192, 2300 + i, { roughness: 1.1, width: 2.4, fill: "solid" });
            return (
              <li key={item.title} className={s.card} data-lib="card">
                <svg viewBox="0 0 320 200" className={s.art} aria-hidden="true" focusable="false">
                  <path d={frame.fill} className={paint[tone]} data-lib="fill" />
                  <path d={frame.outline} className={paint.line} style={{ strokeWidth: 2.4 }} pathLength={1} data-line="" data-lib="outline" />
                  <Drawing />
                </svg>
                <h3>{item.title}</h3>
                <p>{item.text}</p>
              </li>
            );
          })}
        </ul>
      </div>
    </section>
  );
}
