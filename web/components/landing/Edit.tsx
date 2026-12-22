import { peeps } from "@/components/art/peeps";
import { Line, Shape } from "@/components/sketch/Shape";
import paint from "@/components/sketch/paint.module.css";
import { edit } from "@/content/landing";
import { circle, pill, polygon, type Pen, rect, shape, stroke, tick } from "@/lib/sketch";

import s from "./Edit.module.css";
import { Points } from "./Points";

/*
 * The editor, drawn as two pieces: the editor window (her video with its caption, what she said
 * written out with "um" struck through, and the timeline where that moment is cut away), and beside
 * it the same video cut tall for Shorts and Reels. Side by side on a wide screen and one above the
 * other on a phone, so neither shrinks past reading. The window is 560 by 440 units, the tall cut
 * 240 by 440, so side by side in a 560:240 grid they come out the same height.
 *
 * What is in the file is the end of the story: the word struck, the cut closed up, the caption's
 * last word lit, the tall cut made and sent. The page's motion (motion/scenes.ts, "edit") plays it
 * from the start as the drawing scrolls up; the parts it moves carry data-e="…".
 */

const pen: Pen = { roughness: 1.1, width: 2, single: false };
const neat: Pen = { roughness: 0.7, width: 1.8 };

/** A rectangle with round corners, as a path for `shape()`. */
function rounded(x: number, y: number, w: number, h: number, r: number) {
  return `M${x + r} ${y} H${x + w - r} A${r} ${r} 0 0 1 ${x + w} ${y + r} V${y + h - r} A${r} ${r} 0 0 1 ${x + w - r} ${y + h} H${x + r} A${r} ${r} 0 0 1 ${x} ${y + h - r} V${y + r} A${r} ${r} 0 0 1 ${x + r} ${y} Z`;
}

/** A voice waveform from x1 to x2 around y: the same wobble for the same seed. */
function wave(x1: number, x2: number, y: number, seed: number) {
  const points: [number, number][] = [];
  for (let x = x1, i = 0; x <= x2; x += 5, i++) {
    const a = 3 + 7 * Math.abs(Math.sin(i * 0.9 + seed) * Math.cos(i * 0.37 + seed * 0.5));
    points.push([x, y + (i % 2 ? a : -a)]);
  }
  return stroke(points, seed, 1.3);
}

/** The three tracks, top to bottom: the screen, the camera and her voice, each in its colour. */
const TRACKS = [
  { y: 282, tone: "sky" },
  { y: 326, tone: "butter" },
  { y: 370, tone: "sage" },
] as const;

/** On the timeline: the part kept before the cut, the cut itself, and the rest once closed up. */
const KEPT = { x: 112, w: 186 };
const CUT = { x: 300, w: 36 };
const REST = { x: 300, w: 196 };
/** How far the rest sat to the right before the cut closed: the scene reads it from data-shift. */
const CLOSE_UP = CUT.w + 2;

function EditorWindow() {
  const words = edit.editor.words;
  const win = rect(8, 8, 544, 424, 1501, { ...pen, fill: "solid", width: 2.4 });
  const bar = stroke(
    [
      [8, 54],
      [280, 55.5],
      [552, 53.5],
    ],
    1502,
    2,
  );
  const exportPill = shape(pill(436, 17, 98, 28), 1503, { ...neat, fill: "solid" });
  const preview = rect(28, 70, 300, 169, 1504, { ...pen, fill: "solid" });
  const caption = shape(pill(88, 197, 182, 32), 1505, { ...neat, fill: "solid" });
  const strike = stroke(
    [
      [343, 191],
      [368, 189.5],
      [395, 190.5],
    ],
    1506,
    3,
  );
  // The time ruler over the tracks, its marks every 42 units.
  const ruler = [
    stroke(
      [
        [112, 262],
        [322, 263],
        [532, 262],
      ],
      1507,
      1.4,
    ),
    ...Array.from({ length: 11 }, (_, i) =>
      stroke(
        [
          [112 + i * 42, 255],
          [112 + i * 42, 262],
        ],
        1530 + i,
        1.4,
      ),
    ),
  ].join(" ");
  const kept = TRACKS.map((t, i) => rect(KEPT.x, t.y, KEPT.w, 32, 1510 + i, { ...neat, fill: "solid" }));
  const cut = TRACKS.map((t, i) => rect(CUT.x, t.y, CUT.w, 32, 1514 + i, { ...neat, fill: "hatch", gap: 5, angle: -45, weight: 1 }));
  const rest = TRACKS.map((t, i) => rect(REST.x, t.y, REST.w, 32, 1518 + i, { ...neat, fill: "solid" }));
  const voiceY = TRACKS[2].y + 16;
  const waves = { kept: wave(KEPT.x + 6, KEPT.x + KEPT.w - 6, voiceY, 1522), rest: wave(REST.x + 6, REST.x + REST.w - 6, voiceY, 1523) };
  const playhead = stroke(
    [
      [236, 252],
      [236.5, 330],
      [236, 412],
    ],
    1524,
    2.4,
  );
  const head = polygon(
    [
      [228, 246],
      [244, 246],
      [236, 256],
    ],
    1525,
    { roughness: 0.3, width: 1, fill: "solid" },
  );
  const [first, second] = edit.editor.caption;

  return (
    <svg viewBox="0 0 560 440" className={s.window} aria-hidden="true" focusable="false">
      <defs>
        <clipPath id="edit-preview">
          <rect x={30} y={72} width={296} height={165} />
        </clipPath>
      </defs>

      {/* The window: its lines draw and its fills fade in. */}
      <g data-e="frame">
        <Shape parts={win} fill="sheet" draw width={2.4} />
        <Line d={bar} draw width={2} />
        <Shape parts={preview} fill="butter" draw width={2} />
        <Line d={ruler} draw width={1.4} className={s.rule} />
      </g>
      <g data-e="words">
        <text x={28} y={40} fontSize={22} className={s.text}>
          {edit.editor.title}
        </text>
        <text x={348} y={90} fontSize={15} className={`${s.text} ${s.soft}`}>
          {edit.editor.transcript}
        </text>
        {edit.editor.tracks.map((name, i) => (
          <text key={name} x={28} y={TRACKS[i]!.y + 21} fontSize={16} className={`${s.text} ${s.soft}`}>
            {name}
          </text>
        ))}
      </g>

      {/* Export, pressed once the tall cut is made. */}
      <g data-e="export">
        <Shape parts={exportPill} fill="ink" width={1.8} />
        <text x={485} y={36.5} fontSize={15} className={`${s.text} ${s.strong} ${s.onInk}`} textAnchor="middle">
          {edit.editor.export}
        </text>
      </g>

      {/* Her video, and the caption under her. */}
      <g data-e="face">
        <g clipPath="url(#edit-preview)">
          <image href={peeps["peep-14"].src} x={92.5} y={65} width={171} height={231} className={s.blend} />
        </g>
      </g>
      <g data-e="caption">
        <Shape parts={caption} fill="ink" width={1.6} />
        <text x={106} y={219} fontSize={19} className={`${s.text} ${s.strong} ${s.onInk}`}>
          {first}
        </text>
        <text x={168} y={219} fontSize={19} className={`${s.text} ${s.strong} ${s.onInk}`}>
          {second}
        </text>
        {/* Each word lights as it is said; the last one stays lit. */}
        <text x={106} y={219} fontSize={19} className={`${s.text} ${s.strong} ${s.lit}`} opacity={0} data-e="lit-before">
          {first}
        </text>
        <text x={168} y={219} fontSize={19} className={`${s.text} ${s.strong} ${s.lit}`} data-e="lit">
          {second}
        </text>
      </g>

      {/* What she said, a line at a time, with the "um" struck through. */}
      <g data-e="said">
        <text x={348} y={126} fontSize={24} className={s.text}>
          {`${words[0]} ${words[1]}`}
        </text>
      </g>
      <g data-e="said">
        <text x={348} y={162} fontSize={24} className={s.text}>
          {words[2]}
        </text>
      </g>
      <g data-e="said">
        <text x={348} y={198} fontSize={24} className={`${s.text} ${s.soft}`}>
          {words[edit.editor.cut]}
        </text>
        <text x={398} y={198} fontSize={24} className={s.text}>
          {`${words[4]} ${words[5]}`}
        </text>
      </g>
      <Line d={strike} draw width={3} data={{ "data-e": "strike" }} />

      {/* The timeline: what is kept, the moment cut away (gone at the end), and the rest. */}
      {TRACKS.map((t, i) => (
        <g key={t.tone} data-e="clip">
          <Shape parts={kept[i]!} fill={t.tone} width={1.8} />
          {i === 2 ? <Line d={waves.kept} width={1.3} className={s.rule} /> : null}
        </g>
      ))}
      {TRACKS.map((t, i) => (
        <g key={t.tone} data-e="piece" opacity={0}>
          <Shape parts={cut[i]!} hatch="pencil" width={1.6} />
        </g>
      ))}
      <g data-e="rest" data-shift={CLOSE_UP}>
        {TRACKS.map((t, i) => (
          <g key={t.tone} data-e="clip">
            <Shape parts={rest[i]!} fill={t.tone} width={1.8} />
            {i === 2 ? <Line d={waves.rest} width={1.3} className={s.rule} /> : null}
          </g>
        ))}
      </g>

      <g data-e="playhead">
        <Line d={playhead} width={2.4} className={s.playhead} />
        <Shape parts={head} fill="rec" width={0} />
      </g>
    </svg>
  );
}

function TallCut() {
  const frame = shape(rounded(45, 8, 150, 267, 18), 1601, { ...pen, fill: "solid", width: 2.4 });
  const caption = shape(pill(64, 214, 112, 32), 1602, { ...neat, fill: "solid" });
  const tones = ["blush", "butter"] as const;
  const chips = edit.editor.outputs.map((name, i) => {
    const y = 300 + i * 58;
    const cy = y + 23;
    const seed = 1610 + i * 10;
    return {
      name,
      tone: tones[i] ?? "sky",
      cy,
      outline: shape(pill(30, y, 180, 46), seed, { ...neat, fill: "solid" }),
      box: rect(48, cy - 10, 20, 20, seed + 1, { roughness: 0.8, width: 1.6, fill: "solid" }),
      mark: tick(57, cy + 4, 16, seed + 2, 2.6),
      dot: circle(84, cy, 11, seed + 3, { roughness: 0.6, width: 1.2, fill: "solid" }),
    };
  });
  return (
    <svg viewBox="0 0 240 440" className={s.cut} aria-hidden="true" focusable="false">
      <defs>
        <clipPath id="edit-tall">
          <path d={rounded(47, 10, 146, 263, 16)} />
        </clipPath>
      </defs>
      <g data-e="tall">
        <path d={frame.fill} className={paint.butter} />
      </g>
      {/* The same video, tall, with her face kept in the middle. */}
      <g data-e="tall-face">
        <g clipPath="url(#edit-tall)">
          <image href={peeps["peep-14"].src} x={15} y={34} width={210} height={283.5} className={s.blend} />
        </g>
      </g>
      <g data-e="tall">
        <path d={frame.outline} className={paint.line} style={{ strokeWidth: 2.4 }} pathLength={1} data-line="" />
      </g>
      <g data-e="tall-caption">
        <Shape parts={caption} fill="ink" width={1.6} />
        <text x={120} y={236} fontSize={19} className={`${s.text} ${s.strong} ${s.lit}`} textAnchor="middle">
          {edit.editor.caption[edit.editor.lit]}
        </text>
      </g>

      {/* Where the tall cut goes, each ticked as it is sent. */}
      {chips.map((c) => (
        <g key={c.name} data-e="chip">
          <Shape parts={c.outline} fill="sheet" width={1.8} />
          <Shape parts={c.box} fill="sheet" width={1.6} />
          <Line d={c.mark} width={2.6} draw data={{ "data-e": "tick" }} />
          <path d={c.dot.fill} className={paint[c.tone]} />
          <path d={c.dot.outline} className={paint.line} style={{ strokeWidth: 1.2 }} />
          <text x={100} y={c.cy + 7} fontSize={20} className={s.text}>
            {c.name}
          </text>
        </g>
      ))}
    </svg>
  );
}

/** Small drawings beside each point, in the page's colours. 56 by 44 units. */
function PointIcon({ index }: { index: number }) {
  const seed = 1700 + index * 10;
  const p: Pen = { roughness: 1, width: 1.8, fill: "solid" };
  if (index === 0) {
    // A line of words with one struck out.
    const card = rect(3, 6, 50, 32, seed, p);
    const word = rect(9, 23, 20, 10, seed + 1, { ...p, roughness: 0.6, width: 1.2 });
    const lines = [
      stroke(
        [
          [10, 15],
          [46, 14],
        ],
        seed + 2,
        1.8,
      ),
      stroke(
        [
          [34, 28],
          [46, 28],
        ],
        seed + 3,
        1.8,
      ),
    ];
    const strike = stroke(
      [
        [6, 30],
        [32, 26],
      ],
      seed + 4,
      2.6,
    );
    return (
      <svg viewBox="0 0 56 44" aria-hidden="true" focusable="false">
        <Shape parts={card} fill="sheet" draw width={1.8} />
        <Shape parts={word} fill="butter" draw width={1.2} />
        {lines.map((d, i) => (
          <Line key={i} d={d} draw width={1.8} />
        ))}
        <Line d={strike} draw width={2.6} />
      </svg>
    );
  }
  if (index === 1) {
    // A caption bar with its lit word.
    const bar = shape(pill(2, 12, 52, 22), seed, p);
    const lit = rect(30, 18, 17, 10, seed + 1, { ...p, roughness: 0.5, width: 0.01 });
    const word = stroke(
      [
        [10, 23],
        [24, 23],
      ],
      seed + 2,
      2.2,
    );
    return (
      <svg viewBox="0 0 56 44" aria-hidden="true" focusable="false">
        <Shape parts={bar} fill="ink" draw width={1.8} />
        <path d={lit.fill} className={paint.butter} />
        <Line d={word} draw width={2.2} className={s.onInkLine} />
      </svg>
    );
  }
  if (index === 2) {
    // A wide frame with the tall cut taken out of it.
    const wide = rect(2, 10, 52, 26, seed, p);
    const tall = rect(20, 3, 16, 38, seed + 1, p);
    return (
      <svg viewBox="0 0 56 44" aria-hidden="true" focusable="false">
        <Shape parts={wide} fill="sheet" draw width={1.8} />
        <Shape parts={tall} fill="butter" draw width={1.8} />
      </svg>
    );
  }
  // A magnifying glass over the spot that was clicked.
  const lens = circle(22, 19, 30, seed, p);
  const handle = stroke(
    [
      [33, 30],
      [44, 41],
    ],
    seed + 1,
    3.4,
  );
  const cursor = polygon(
    [
      [17, 11],
      [29, 21],
      [23, 22],
      [21, 28],
    ],
    seed + 2,
    { ...p, roughness: 0.4, width: 1.4 },
  );
  return (
    <svg viewBox="0 0 56 44" aria-hidden="true" focusable="false">
      <Shape parts={lens} fill="sheet" draw width={1.8} />
      <Line d={handle} draw width={3.4} />
      <Shape parts={cursor} fill="ink" draw width={1.4} />
    </svg>
  );
}

export function Edit() {
  return (
    <section id={edit.id} className={s.edit} aria-labelledby="edit-title" data-scene="edit">
      <div className="wrap">
        <div className={`head ${s.head}`}>
          <h2 id="edit-title" data-reveal="lines">
            {edit.title}
          </h2>
          <p>{edit.lead}</p>
        </div>
        <figure className={s.board} role="img" aria-label={edit.description} data-e="board">
          <EditorWindow />
          <TallCut />
        </figure>
        <Points items={edit.points} icon={(i) => <PointIcon index={i} />} />
      </div>
    </section>
  );
}
