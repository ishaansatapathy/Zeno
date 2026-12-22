import { doodles, peeps } from "@/components/art/peeps";
import { Line, Shape } from "@/components/sketch/Shape";
import { how } from "@/content/landing";
import { arrowhead, circle, pill, polygon, rect, shape, stroke, tick } from "@/lib/sketch";

import s from "./HowItWorks.module.css";

/*
 * The four frames of "How it works", each an SVG 400 by 300 units drawn by rough.js on the server.
 * Parts the page's motion plays carry data-a="…" (motion/scenes.ts, "how"); without motion every
 * part is simply in its finished place.
 */

const VIEW = "0 0 400 300";

function Svg({ children }: { children: React.ReactNode }) {
  return (
    <svg viewBox={VIEW} className={s.drawing} aria-hidden="true" focusable="false">
      {children}
    </svg>
  );
}

const cloudPath = (x: number, y: number, k: number) =>
  `M${x} ${y} c${-22 * k} 0 ${-26 * k} ${-26 * k} ${-6 * k} ${-30 * k} c${-2 * k} ${-24 * k} ${30 * k} ${-30 * k} ${44 * k} ${-14 * k} c${10 * k} ${-22 * k} ${50 * k} ${-20 * k} ${53 * k} ${4 * k} c${20 * k} 0 ${24 * k} ${38 * k} ${2 * k} ${40 * k} Z`;

/** 1. The recorder's start screen: three choices ticked, and the button. */
export function PickDrawing() {
  const step = how.steps[0];
  const card = rect(98, 22, 204, 256, 401, { fill: "solid", width: 2.4 });
  const rule = stroke(
    [
      [114, 74],
      [200, 75],
      [286, 73],
    ],
    402,
    1.6,
  );
  const rows = [104, 142, 180];
  const boxes = rows.map((y, i) => rect(118, y - 14, 22, 22, 410 + i, { fill: "solid", width: 1.8, roughness: 0.8 }));
  const ticks = rows.map((y, i) => tick(127, y + 3, 15, 420 + i, 2.8));
  const button = shape(pill(116, 212, 168, 46), 430, { fill: "solid", width: 2, roughness: 0.8 });
  const cursor = polygon(
    [
      [0, 0],
      [0, 27],
      [7, 21],
      [12, 32],
      [18, 29],
      [13, 19],
      [22, 19],
    ],
    431,
    { fill: "solid", width: 1.8, roughness: 0.5 },
  );
  return (
    <Svg>
      <Shape parts={card} fill="sheet" width={2.4} />
      <text x={118} y={60} className={s.mark}>
        zeno
      </text>
      <circle cx={191} cy={41} r={4.5} className={s.recDot} />
      <Line d={rule} width={1.6} />
      {rows.map((y, i) => (
        <g key={y}>
          <Shape parts={boxes[i]!} fill="sheet" width={1.8} />
          <Line d={ticks[i]!} width={2.8} draw data={{ "data-a": "tick" }} />
          <text x={152} y={y + 4} className={s.label}>
            {step.options[i]}
          </text>
        </g>
      ))}
      <g data-a="button">
        <Shape parts={button} fill="ink" width={2} />
        <text x={200} y={241} className={s.buttonText} textAnchor="middle">
          {step.button}
        </text>
      </g>
      <g transform="translate(256 232)">
        <g data-a="cursor">
          <Shape parts={cursor} fill="sheet" width={1.8} />
        </g>
      </g>
    </Svg>
  );
}

/** 2. Talking: the camera on, each second saved and sent up, and the crash it survives. */
export function TalkDrawing() {
  const step = how.steps[1];
  const bubble = circle(74, 84, 112, 440, { fill: "solid", width: 2.4 });
  const waves = [14, 26, 38].map((r, i) =>
    stroke(
      [
        [134 + r * 0.55, 84 - r],
        [134 + r, 84],
        [134 + r * 0.55, 84 + r],
      ],
      441 + i,
      1.8,
    ),
  );
  const seconds = Array.from({ length: 6 }, (_, i) => rect(22 + i * 34, 154, 28, 28, 450 + i, { fill: "solid", width: 1.8, roughness: 0.8 }));
  // The cloud's right-hand curve bulges about 15 units past its last point: keep it inside the frame.
  const cloud = shape(cloudPath(284, 92, 1), 460, { fill: "solid", width: 2 });
  const up = stroke(
    [
      [222, 150],
      [250, 122],
      [284, 102],
    ],
    461,
    1.8,
  );
  const upTip = arrowhead([263, 111], [284, 102], 462, 9);
  // From the end of the note (it ends at x 214) to the person dropping everything.
  const note = stroke(
    [
      [222, 252],
      [238, 254],
      [256, 240],
    ],
    463,
    1.8,
  );
  const noteTip = arrowhead([245, 250], [256, 240], 464, 9);
  return (
    <Svg>
      <defs>
        <clipPath id="how-bubble">
          <circle cx={74} cy={84} r={52} />
        </clipPath>
      </defs>
      <path d={bubble.fill} className={s.fillButter} />
      <g clipPath="url(#how-bubble)">
        <image href={peeps["peep-14"].src} x={18} y={30} width={112} height={151.2} className={s.blend} />
      </g>
      <Line d={bubble.outline} width={2.4} />
      <g data-a="waves">
        {waves.map((d, i) => (
          <Line key={i} d={d} width={1.8} />
        ))}
      </g>
      {seconds.map((sec, i) => (
        <g key={i} data-a="second">
          <Shape parts={sec} fill="sheet" width={1.8} />
        </g>
      ))}
      <text x={22} y={208} className={s.small}>
        1 s, 2 s, 3 s …
      </text>
      <Shape parts={cloud} fill="sheet" width={2} />
      <Line d={up} draw data={{ "data-a": "up" }} />
      <Line d={upTip} />
      <g data-a="crash">
        <image href={doodles.clumsy.src} x={236} y={168} width={164} height={123} />
      </g>
      <text x={22} y={256} className={s.hand}>
        {step.note}
      </text>
      <Line d={note} draw data={{ "data-a": "note" }} />
      <Line d={noteTip} />
    </Svg>
  );
}

/** 3. Stop: the button, the link copied, and how long it took. */
export function StopDrawing() {
  const step = how.steps[2];
  const ring = circle(102, 136, 148, 470, { fill: "solid", width: 2.6 });
  const square = rect(74, 108, 56, 56, 471, { fill: "solid", width: 2, roughness: 0.7 });
  const burst = [
    [
      [42, 56],
      [32, 44],
    ],
    [
      [102, 46],
      [102, 30],
    ],
    [
      [162, 56],
      [173, 44],
    ],
  ].map((pts, i) => stroke(pts as [number, number][], 472 + i, 2.2));
  const arrow = stroke(
    [
      [184, 132],
      [204, 124],
      [224, 128],
    ],
    476,
    2,
  );
  const arrowTip = arrowhead([212, 124], [224, 128], 477, 9);
  const chip = shape(pill(230, 104, 156, 48), 478, { fill: "solid", width: 2, roughness: 0.8 });
  const chipTick = tick(250, 134, 14, 479, 2.8);
  const watch = circle(262, 234, 66, 480, { fill: "solid", width: 2.2 });
  const crown = rect(256, 192, 12, 9, 481, { fill: "solid", width: 1.4, roughness: 0.5 });
  return (
    <Svg>
      <g data-a="stop">
        <Shape parts={ring} fill="sheet" width={2.6} />
        <Shape parts={square} fill="ink" width={2} />
      </g>
      <g data-a="burst">
        {burst.map((d, i) => (
          <Line key={i} d={d} width={2.2} />
        ))}
      </g>
      <Line d={arrow} draw data={{ "data-a": "arrow" }} />
      <Line d={arrowTip} />
      <g data-a="chip">
        <Shape parts={chip} fill="sheet" width={2} />
        <Line d={chipTick} width={2.8} />
        <text x={266} y={134} className={s.label}>
          {step.copied}
        </text>
      </g>
      <Shape parts={crown} fill="ink" width={1.4} />
      <Shape parts={watch} fill="sheet" width={2.2} />
      {/* A stopwatch that goes round once a second, stopped at 0.18 of a turn. */}
      <g transform="translate(262 234)">
        <line x1={0} y1={0} x2={0} y2={-23} transform="rotate(64.8)" className={s.hand1} data-a="hand" />
      </g>
      <circle cx={262} cy={234} r={3} className={s.inkDot} />
      <text x={306} y={244} className={s.big} data-a="time">
        {step.time}
      </text>
    </Svg>
  );
}

/** 4. Watching: someone with the video, and the sizes it comes in. */
export function WatchDrawing() {
  const step = how.steps[3];
  const laptop = rect(214, 30, 156, 96, 490, { fill: "solid", width: 2.2 });
  const base = polygon(
    [
      [202, 126],
      [382, 126],
      [394, 140],
      [190, 140],
    ],
    491,
    { fill: "solid", width: 2, roughness: 0.7 },
  );
  const phone = rect(214, 164, 58, 104, 492, { fill: "solid", width: 2.2 });
  const tablet = rect(284, 168, 108, 76, 493, { fill: "solid", width: 2.2 });
  // Room for four bars and the word (44 units wide) with even margins.
  const audio = shape(pill(284, 254, 108, 30), 494, { fill: "solid", width: 1.8, roughness: 0.7 });
  const play = (x: number, y: number, k: number, seed: number) =>
    polygon(
      [
        [x - 6 * k, y - 8 * k],
        [x + 9 * k, y],
        [x - 6 * k, y + 8 * k],
      ],
      seed,
      { fill: "solid", width: 1.2, roughness: 0.4 },
    );
  return (
    <Svg>
      <image href={doodles.reading.src} x={-6} y={84} width={212} height={159} data-a="reader" />
      <g data-a="device">
        <Shape parts={laptop} fill="sheet" width={2.2} />
        <Shape parts={base} fill="sheet" width={2} />
        <Shape parts={play(292, 70, 1.4, 495)} fill="ink" width={1.2} />
        <text x={292} y={110} className={s.label} textAnchor="middle">
          {step.qualities[0]}
        </text>
      </g>
      <g data-a="device">
        <Shape parts={tablet} fill="sheet" width={2.2} />
        <Shape parts={play(338, 198, 1.1, 496)} fill="ink" width={1.2} />
        <text x={338} y={232} className={s.label} textAnchor="middle">
          {step.qualities[1]}
        </text>
      </g>
      <g data-a="device">
        <Shape parts={phone} fill="sheet" width={2.2} />
        <Shape parts={play(243, 206, 1, 497)} fill="ink" width={1.2} />
        <text x={243} y={248} className={s.label} textAnchor="middle">
          {step.qualities[2]}
        </text>
      </g>
      <g data-a="device">
        <Shape parts={audio} fill="sheet" width={1.8} />
        <g className={s.wave}>
          {[0, 1, 2, 3].map((i) => (
            <rect key={i} x={298 + i * 7} y={262} width={4} height={14} rx={2} />
          ))}
        </g>
        <text x={332} y={275} className={s.label}>
          {step.qualities[3]}
        </text>
      </g>
    </Svg>
  );
}
