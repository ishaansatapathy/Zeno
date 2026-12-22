import { peeps } from "@/components/art/peeps";
import { Line, Shape } from "@/components/sketch/Shape";
import paint from "@/components/sketch/paint.module.css";
import { live } from "@/content/landing";
import { arrowhead, circle, ellipse, pill, polygon, type Pen, rect, shape, slice, stroke, tick } from "@/lib/sketch";

import s from "./Live.module.css";
import { Points } from "./Points";

/*
 * Live streaming from the Zeno studio, drawn as one scene on the section's sky: the studio going
 * live, the platforms ticked for this stream, the stream running out to each of them (wide or
 * tall), and the chat that comes back.
 *
 * It is drawn twice, wide (1200 by 496 units) for screens 760px and wider, and tall (400 by 618)
 * below that, because a phone would shrink the wide one past reading. Both carry the same data-l
 * hooks; the page's motion (motion/scenes.ts, "live") builds each up as it scrolls into view, and
 * without motion both are simply finished.
 */

type Tone = "blush" | "lilac" | "butter";
type Box = readonly [x: number, y: number, w: number, h: number];

/** Where everything in the studio window goes, in one layout's units. */
type StudioPlan = {
  win: Box;
  /** The rule under the title bar. */
  bar: number;
  title: readonly [x: number, y: number, size: number];
  /** The LIVE pill, and its text size. */
  pill: Box;
  pillText: number;
  /** The scene being streamed, 16:9: her shared screen, with a slide on it. */
  preview: Box;
  /** The slide: the same fractions lesson as the hero, three quarters of a pie and some words. */
  card: Box;
  pie: readonly [cx: number, cy: number, d: number];
  /** Lines standing for the slide's words: x from, x to, and a y per line (the first is the heading). */
  slide: readonly [x1: number, x2: number, ys: readonly number[]];
  /** The camera bubble: centre and diameter. */
  bubble: readonly [cx: number, cy: number, d: number];
  go: Box;
  goText: number;
  /** Microphone and camera buttons: centre and diameter. */
  knobs: readonly (readonly [cx: number, cy: number, d: number])[];
  /** The chat column: a rule down its side, its heading, three comments and her reply. */
  chatRule: readonly [x: number, y1: number, y2: number];
  chatHead: readonly [x: number, y: number, size: number];
  comments: readonly Box[];
  reply: Box;
  /** A monitor stand, where there is room for one. */
  stand?: { post: readonly [x: number, y1: number, y2: number]; foot: readonly [x1: number, x2: number, y: number] };
};

const pen: Pen = { roughness: 1.2, width: 2, single: false };
const neat: Pen = { roughness: 0.8, width: 1.8 };

/** The comments' platforms, in order: two from YouTube, one from Twitch between them. */
const commentTones: readonly Tone[] = ["blush", "lilac", "blush"];

function Studio({ plan, id }: { plan: StudioPlan; id: string }) {
  const [wx, wy, ww, wh] = plan.win;
  const win = rect(wx, wy, ww, wh, 1101, { ...pen, fill: "solid" });
  const bar = stroke(
    [
      [wx, plan.bar],
      [wx + ww / 2, plan.bar + 1.5],
      [wx + ww, plan.bar - 0.5],
    ],
    1102,
    2,
  );
  const [px, py, pw, ph] = plan.pill;
  const livePill = shape(pill(px, py, pw, ph), 1103, { ...neat, fill: "solid" });
  const [vx, vy, vw, vh] = plan.preview;
  const preview = rect(vx, vy, vw, vh, 1104, { ...pen, fill: "solid" });
  const [cx, cy, cw, ch] = plan.card;
  const card = rect(cx, cy, cw, ch, 1105, { ...neat, fill: "solid" });
  const [pcx, pcy, pd] = plan.pie;
  const rim = circle(pcx, pcy, pd, 1106, neat);
  const shaded = slice(pcx, pcy, pd - 4, 0, Math.PI * 1.5, 1108, { fill: "hatch", gap: pd / 10, weight: 1.8, angle: -50, width: 0.01 });
  const cuts = stroke(
    [
      [pcx, pcy - pd / 2 + 1],
      [pcx, pcy],
      [pcx + pd / 2 - 1, pcy],
    ],
    1107,
    1.6,
  );
  const [sx1, sx2, sys] = plan.slide;
  const slide = sys.map((y, i) =>
    stroke(
      [
        [sx1, y],
        [(sx1 + sx2) / 2, y + (i % 2 ? 1.2 : -0.8)],
        [sx2 - (i ? 12 * i : 0), y],
      ],
      1110 + i,
      i ? 1.6 : 2.8,
    ),
  );
  const [bx, by, bd] = plan.bubble;
  const ring = circle(bx, by, bd, 1120, { ...neat, fill: "solid", width: 2.2 });
  const [gx, gy, gw, gh] = plan.go;
  const go = shape(pill(gx, gy, gw, gh), 1121, { ...neat, fill: "solid", width: 2 });
  const knobs = plan.knobs.map(([cx, cy, d], i) => circle(cx, cy, d, 1122 + i, { ...neat, fill: "solid" }));
  const mic = ellipse(plan.knobs[0]![0], plan.knobs[0]![1] - 2, plan.knobs[0]![2] * 0.24, plan.knobs[0]![2] * 0.46, 1125, neat);
  const lens = circle(plan.knobs[1]![0], plan.knobs[1]![1], plan.knobs[1]![2] * 0.36, 1126, neat);
  const [rx, ry1, ry2] = plan.chatRule;
  const chatRule = stroke(
    [
      [rx, ry1],
      [rx + 1, (ry1 + ry2) / 2],
      [rx, ry2],
    ],
    1127,
    1.4,
  );
  const comments = plan.comments.map(([x, y, w, h], i) => ({
    box: rect(x, y, w, h, 1130 + i, { ...neat, fill: "solid" }),
    dot: circle(x + 14, y + 15, 11, 1134 + i, { roughness: 0.6, width: 1.2, fill: "solid" }),
    lines: [
      stroke(
        [
          [x + 27, y + 15],
          [x + w - 12, y + 14],
        ],
        1137 + i,
        1.5,
      ),
      stroke(
        [
          [x + 12, y + h - 14],
          [x + w - 34 + i * 8, y + h - 15],
        ],
        1140 + i,
        1.5,
      ),
    ],
  }));
  const [qx, qy, qw, qh] = plan.reply;
  const reply = {
    box: rect(qx, qy, qw, qh, 1143, { ...neat, fill: "solid", width: 2 }),
    lines: [
      stroke(
        [
          [qx + 12, qy + 14],
          [qx + qw - 12, qy + 13],
        ],
        1144,
        1.6,
      ),
      stroke(
        [
          [qx + 12, qy + qh - 12],
          [qx + qw - 30, qy + qh - 12],
        ],
        1145,
        1.6,
      ),
    ],
  };
  const stand = plan.stand
    ? [
        stroke(
          [
            [plan.stand.post[0], plan.stand.post[1]],
            [plan.stand.post[0] - 1, plan.stand.post[2]],
          ],
          1146,
          2,
        ),
        stroke(
          [
            [plan.stand.foot[0], plan.stand.foot[2] + 1],
            [plan.stand.foot[1], plan.stand.foot[2] - 1],
          ],
          1147,
          2,
        ),
      ]
    : [];
  const [tx, ty, tsize] = plan.title;
  const [hx, hy, hsize] = plan.chatHead;

  return (
    <>
      <defs>
        <clipPath id={`live-bubble-${id}`}>
          <circle cx={bx} cy={by} r={bd / 2 - 4} />
        </clipPath>
      </defs>

      {/* The window and everything drawn in it: the fills fade in as the lines draw. */}
      <g data-l="studio">
        {stand.map((d, i) => (
          <Line key={i} d={d} draw width={2.2} />
        ))}
        <Shape parts={win} fill="sheet" draw width={2.4} />
        <Line d={bar} draw width={2} />
        <Shape parts={preview} fill="paper" draw width={2} />
        <Shape parts={card} fill="sheet" draw width={1.8} />
        <path d={shaded.hatch} className={`${paint.hatch} ${paint["hatch-butter"]}`} pathLength={1} data-line="" />
        <Shape parts={rim} draw width={1.8} />
        <Line d={cuts} draw width={1.6} />
        {slide.map((d, i) => (
          <Line key={i} d={d} draw width={i ? 1.6 : 3} />
        ))}
        {knobs.map((k, i) => (
          <Shape key={i} parts={k} fill="sheet" draw width={1.8} />
        ))}
        <Shape parts={mic} draw width={1.6} />
        <Shape parts={lens} draw width={1.6} />
        <Line d={chatRule} draw width={1.4} className={s.rule} />
      </g>
      <g data-l="words">
        <text x={tx} y={ty} fontSize={tsize} className={s.text}>
          {live.studio.title}
        </text>
        <text x={hx} y={hy} fontSize={hsize} className={`${s.text} ${s.soft}`}>
          {live.studio.chat}
        </text>
        <Shape parts={livePill} fill="sheet" width={1.8} />
        <text x={px + ph} y={py + ph * 0.72} fontSize={plan.pillText} className={`${s.text} ${s.strong}`}>
          {live.studio.live}
        </text>
      </g>

      {/* The light in the LIVE pill comes on once "Go live" is pressed. */}
      <g data-l="dot">
        <circle cx={px + ph / 2 + 1} cy={py + ph / 2} r={ph * 0.21} className={s.recDot} />
      </g>

      <g data-l="go">
        <Shape parts={go} fill="ink" width={2} />
        <text x={gx + gw / 2} y={gy + gh * 0.66} fontSize={plan.goText} className={`${s.text} ${s.strong} ${s.onInk}`} textAnchor="middle">
          {live.studio.button}
        </text>
      </g>

      {/* The teacher on camera. */}
      <g data-l="face">
        <path d={ring.fill} className={paint.butter} />
        <g clipPath={`url(#live-bubble-${id})`}>
          <image href={peeps["peep-14"].src} x={bx - bd / 2} y={by - bd * 0.54} width={bd} height={bd * 1.35} className={s.blend} />
        </g>
        <path d={ring.outline} className={paint.line} style={{ strokeWidth: 2.2 }} />
      </g>

      {comments.map((c, i) => (
        <g key={i} data-l="chat">
          <Shape parts={c.box} fill="sheet" width={1.7} />
          <path d={c.dot.fill} className={paint[commentTones[i]!]} />
          <path d={c.dot.outline} className={paint.line} style={{ strokeWidth: 1.2 }} />
          {c.lines.map((d, j) => (
            <Line key={j} d={d} width={1.5} className={s.rule} />
          ))}
        </g>
      ))}
      {/* Her answer, from the same chat. */}
      <g data-l="chat">
        <Shape parts={reply.box} fill="butter" width={2} />
        {reply.lines.map((d, j) => (
          <Line key={j} d={d} width={1.6} />
        ))}
      </g>
    </>
  );
}

/**
 * The stream's way to each platform. Drawn in three steps by the page's motion: the trunk (and,
 * tall, the line down the side) as "route", then every branch together, then the arrowheads.
 */
function Branches({ branches }: { branches: readonly { line: string; tip: string }[] }) {
  return (
    <>
      {branches.map((b, i) => (
        <Line key={i} d={b.line} draw width={2.3} data={{ "data-l": "branch" }} />
      ))}
      {branches.map((b, i) => (
        <Line key={i} d={b.tip} draw width={2.3} data={{ "data-l": "arrow" }} />
      ))}
    </>
  );
}

/** One platform: its ticked box, its name, and the shape it is sent (wide or tall), in its colour. */
function Chip({ x, cy, w, h, index, size, wide }: { x: number; cy: number; w: number; h: number; index: number; size: number; wide: boolean }) {
  const d = live.destinations[index]!;
  const seed = 1200 + index * 10 + (wide ? 0 : 5);
  const outline = shape(pill(x, cy - h / 2, w, h), seed, { ...neat, fill: "solid" });
  const boxSize = Math.round(h * 0.45);
  const bx = x + h * 0.32;
  const box = rect(bx, cy - boxSize / 2, boxSize, boxSize, seed + 1, { roughness: 0.8, width: 1.8, fill: "solid" });
  const mark = tick(bx + boxSize * 0.46, cy + boxSize * 0.22, boxSize * 0.78, seed + 2, 2.8);
  const dotX = bx + boxSize + h * 0.32;
  const dot = circle(dotX, cy, h * 0.2, seed + 3, { roughness: 0.6, width: 1.2, fill: "solid" });
  const frame = { roughness: 0.8, width: 1.8, fill: "solid" } as const;
  // What the platform is sent: a wide frame or a tall one, at the chip's right end, with a play mark.
  const [ow, oh] = d.shape === "wide" ? [h * 0.74, h * 0.46] : [h * 0.42, h * 0.72];
  const ox = x + w - h * 0.5 - ow;
  const out = rect(ox, cy - oh / 2, ow, oh, seed + 4, frame);
  const p = h * 0.09;
  const play = polygon(
    [
      [ox + ow / 2 - p * 0.8, cy - p],
      [ox + ow / 2 + p, cy],
      [ox + ow / 2 - p * 0.8, cy + p],
    ],
    seed + 6,
    { roughness: 0.3, width: 1, fill: "solid" },
  );
  return (
    <g data-l="chip">
      <Shape parts={outline} fill="sheet" width={1.9} />
      <Shape parts={box} fill="sheet" width={1.8} />
      <Line d={mark} width={2.8} draw data={{ "data-l": "tick" }} />
      <path d={dot.fill} className={paint[d.tone]} />
      <path d={dot.outline} className={paint.line} style={{ strokeWidth: 1.2 }} />
      <text x={dotX + h * 0.26} y={cy + size * 0.34} fontSize={size} className={s.text}>
        {d.name}
      </text>
      <g data-l="out">
        <Shape parts={out} fill={d.tone} width={1.8} />
        <Shape parts={play} fill="ink" width={1} />
      </g>
    </g>
  );
}

const WIDE: StudioPlan = {
  win: [24, 40, 576, 392],
  bar: 88,
  title: [48, 73, 22],
  pill: [482, 54, 96, 26],
  pillText: 15,
  preview: [48, 108, 368, 207],
  card: [214, 124, 186, 116],
  pie: [256, 182, 58],
  slide: [300, 386, [156, 180, 202, 224]],
  bubble: [138, 252, 150],
  go: [48, 344, 140, 46],
  goText: 19,
  knobs: [
    [226, 367, 40],
    [276, 367, 40],
  ],
  chatRule: [431, 100, 424],
  chatHead: [448, 132, 18],
  comments: [
    [446, 146, 130, 50],
    [446, 206, 130, 50],
    [446, 266, 130, 50],
  ],
  reply: [476, 330, 100, 46],
  stand: { post: [312, 432, 470], foot: [256, 368, 476] },
};

function WideDrawing() {
  const origin: [number, number] = [742, 236];
  const chipX = 862;
  const centres = [120, 236, 352];
  const trunk = stroke(
    [
      [600, 236],
      [671, 238],
      origin,
    ],
    1250,
    2.3,
  );
  const branches = live.destinations.map((_, i) => {
    const cy = centres[i]!;
    const bend = cy - origin[1];
    return {
      line: stroke(
        [
          origin,
          [origin[0] + 36, origin[1] + bend * 0.2],
          [chipX - 46, cy - bend * 0.06],
          [chipX - 4, cy],
        ],
        1260 + i,
        2.3,
      ),
      tip: arrowhead([chipX - 16, cy], [chipX - 3, cy], 1270 + i, 12),
    };
  });
  return (
    <svg viewBox="0 0 1200 496" className={s.wide} aria-hidden="true" focusable="false">
      <Studio plan={WIDE} id="wide" />
      <Line d={trunk} draw width={2.3} data={{ "data-l": "route" }} />
      <Branches branches={branches} />
      {live.destinations.map((d, i) => (
        <Chip key={d.name} x={chipX} cy={centres[i]!} w={312} h={64} index={i} size={26} wide />
      ))}
    </svg>
  );
}

const TALL: StudioPlan = {
  win: [12, 12, 376, 300],
  bar: 48,
  title: [26, 37, 17],
  pill: [304, 22, 74, 20],
  pillText: 12,
  preview: [24, 60, 232, 130],
  card: [126, 70, 122, 76],
  pie: [154, 108, 38],
  slide: [182, 238, [92, 108, 122, 136]],
  bubble: [78, 152, 100],
  go: [24, 226, 110, 38],
  goText: 15,
  knobs: [
    [158, 245, 30],
    [196, 245, 30],
  ],
  chatRule: [259, 56, 304],
  chatHead: [270, 76, 14],
  comments: [
    [266, 86, 112, 42],
    [266, 136, 112, 42],
    [266, 186, 112, 42],
  ],
  reply: [290, 238, 88, 38],
};

function TallDrawing() {
  const chipX = 46;
  const centres = [444, 514, 584];
  const last = centres.at(-1)!;
  const trunk = stroke(
    [
      [200, 312],
      [199, 346],
      [200, 374],
    ],
    1350,
    2.3,
  );
  // From the trunk, left and down the side, with a branch into each platform.
  const bus = stroke(
    [
      [200, 374],
      [118, 384],
      [40, 400],
      [27, 426],
      [28, (426 + last) / 2],
      [28, last],
    ],
    1351,
    2.3,
  );
  const branches = centres.map((cy, i) => ({
    line: stroke(
      [
        [28, cy],
        [36, cy - 1],
        [chipX - 3, cy],
      ],
      1360 + i,
      2.3,
    ),
    tip: arrowhead([chipX - 13, cy], [chipX - 2, cy], 1370 + i, 10),
  }));
  return (
    <svg viewBox="0 0 400 618" className={s.tall} aria-hidden="true" focusable="false">
      <Studio plan={TALL} id="tall" />
      <Line d={trunk} draw width={2.3} data={{ "data-l": "route" }} />
      <Line d={bus} draw width={2.3} data={{ "data-l": "route" }} />
      <Branches branches={branches} />
      {live.destinations.map((d, i) => (
        <Chip key={d.name} x={chipX} cy={centres[i]!} w={340} h={54} index={i} size={22} wide={false} />
      ))}
    </svg>
  );
}

/** Small drawings beside each point, in the page's colours. 56 by 44 units. */
function PointIcon({ index }: { index: number }) {
  const seed = 1400 + index * 10;
  const p: Pen = { roughness: 1, width: 1.8, fill: "solid" };
  const icons: readonly (readonly [parts: ReturnType<typeof rect>, fill: "sheet" | Tone | "sky" | "sage"])[] =
    index === 0
      ? [[rect(8, 8, 28, 28, seed, p), "sheet"]]
      : index === 1
        ? [
            [rect(2, 12, 32, 20, seed, p), "blush"],
            [rect(40, 4, 14, 36, seed + 1, p), "butter"],
          ]
        : index === 2
          ? [
              [rect(2, 4, 34, 18, seed, p), "blush"],
              [rect(18, 24, 36, 16, seed + 1, p), "lilac"],
            ]
          : [
              [rect(4, 6, 48, 32, seed, p), "sheet"],
              [rect(10, 12, 8, 20, seed + 1, p), "butter"],
              [rect(22, 12, 8, 20, seed + 2, p), "sage"],
            ];
  const lines = index === 0 ? [tick(20, 28, 20, seed + 5, 2.8)] : [];
  return (
    <svg viewBox="0 0 56 44" aria-hidden="true" focusable="false">
      {icons.map(([part, fill], i) => (
        <Shape key={i} parts={part} fill={fill} draw width={1.8} />
      ))}
      {lines.map((d, i) => (
        <Line key={i} d={d} width={2.8} draw />
      ))}
    </svg>
  );
}

export function Live() {
  return (
    <section id={live.id} className={s.live} aria-labelledby="live-title" data-scene="live">
      <div className="wrap">
        <div className={`head ${s.head}`}>
          <h2 id="live-title" data-reveal="lines">
            {live.title}
          </h2>
          <p>{live.lead}</p>
        </div>
        <figure className={s.stage} role="img" aria-label={live.description} data-l="stage">
          <WideDrawing />
          <TallDrawing />
        </figure>
        <Points items={live.points} icon={(i) => <PointIcon index={i} />} />
      </div>
    </section>
  );
}
