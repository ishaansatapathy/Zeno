// What moves on the landing page, section by section. Each scene finds its section by data-scene
// and its parts by data-* hooks the server rendered; a missing part means the scene does nothing.
//
// Every scene runs inside the gsap.matchMedia() context in Motion.tsx, so everything made here
// (tweens, timelines, ScrollTriggers, SplitTexts) is reverted when that context is: for reduced
// motion, a change of screen width, or leaving the page. Reverted, each element is exactly as the
// server drew it: finished and in place. Nothing here is needed to read the page.

import gsap from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { SplitText } from "gsap/SplitText";

import { clock, playerClock } from "@/lib/clock";

export type SceneContext = {
  /** A wide screen (the storyboard becomes a rail that is scrolled sideways). */
  wide: boolean;
};

export type Scene = (context: SceneContext) => (() => void) | void;

function one<T extends Element = HTMLElement>(selector: string, root: ParentNode = document): T | null {
  return root.querySelector<T>(selector);
}

function all<T extends Element = HTMLElement>(selector: string, root: ParentNode = document): T[] {
  return [...root.querySelectorAll<T>(selector)];
}

/**
 * GSAP puts an SVG element's transform origin into the transform itself (and sets the CSS origin to
 * 0 0), so a part it scales or turns must not carry CSS transform-box or transform-origin: they
 * would move the origin a second time and the part would wander while it animates.
 */
const CENTRE = "50% 50%";

/*
 * Lines are drawn on by moving a dash along them: each has pathLength 1, so its dash offset runs
 * from 1 (none of it shows) to 0 (all of it). GSAP rounds px values to whole pixels unless a tween
 * says autoRound: false, and rounded, every line would jump from nothing to whole instead of drawing.
 */
function hidden(): gsap.TweenVars {
  return { strokeDashoffset: 1 };
}

function drawn(vars: gsap.TweenVars = {}): gsap.TweenVars {
  return { ...vars, strokeDashoffset: 0, autoRound: false };
}

function undrawn(vars: gsap.TweenVars = {}): gsap.TweenVars {
  return { ...vars, strokeDashoffset: 1, autoRound: false };
}

/** Section headings: each line rises into its own mask, then the sentence under it follows. */
const headings: Scene = () => {
  for (const heading of all("[data-reveal='lines']")) {
    const start = () => ({ trigger: heading, start: "top 88%", once: true });
    SplitText.create(heading, {
      type: "lines",
      mask: "lines",
      // Spans, not divs: a heading may hold only phrasing content. globals.css makes them blocks.
      tag: "span",
      linesClass: "split-line",
      autoSplit: true,
      // Returned, so a re-split (new fonts, new width) carries on from where this one had got to.
      onSplit: (split) =>
        gsap.from(split.lines, { yPercent: 112, duration: 1.15, ease: "expo.out", stagger: 0.09, scrollTrigger: start() }),
    });
    const lead = heading.parentElement?.querySelector(":scope > p");
    if (lead) gsap.from(lead, { y: 18, opacity: 0, duration: 1, delay: 0.25, ease: "power2.out", scrollTrigger: start() });
  }
};

/**
 * The hero, told on a loop. The drawing in the file is the end of the story (link copied, plane
 * landed, three people watching), so each round starts there, holds it, puts it away, and tells it
 * again: record five seconds (the clock runs, the face talks, pieces float up to the cloud), stop,
 * the link is copied 0.18 s later (as measured), and a paper plane carries it to the three people,
 * whose players light up as it passes. Because a round ends where the next begins, going round is
 * seamless: GSAP rewinds every part to how it was at the start, which is how it already looks.
 */
const hero: Scene = () => {
  const root = one("[data-scene='hero']");
  if (!root) return;
  const part = <T extends Element = SVGElement>(name: string) => all<T>(`[data-h='${name}']`, root);
  const [rec] = part("rec");
  const [link] = part("link");
  const [clockText] = part("clock");
  const [stop] = part("stop");
  const [burst] = part("burst");
  const [tickMark] = part("tick");
  const [face] = part("face");
  const [trail] = part("trail");
  const [route] = part<SVGPathElement>("route");
  const [plane] = part("plane");
  const chunks = part("chunk");
  const plays = part("play");
  if (!rec || !link || !clockText || !stop || !burst || !tickMark || !face || !trail || !route || !plane) return;

  const HOLD = 2; // the finished drawing, before the story starts again
  const REC = HOLD + 0.35;
  const RECORDED = 5;
  const STOP = REC + RECORDED + 0.1;
  const COPIED = STOP + 0.18;
  const FLY = STOP + 0.6;
  const FLIGHT = 2.3;
  /** When the plane is over each player (tile 0 is the last it reaches), as a share of the flight. */
  const PASSES = [0.8, 0.6, 0.44];

  // The pieces show only while they fly up.
  gsap.set(chunks, { opacity: 0 });

  // The plane is placed along its route by hand (point and heading), so where it lands is exactly
  // where the file has it resting; put back as it was when the motion stops.
  const rest = plane.getAttribute("transform") ?? "";
  const length = route.getTotalLength();
  const flight = { p: 1 };
  const place = () => {
    const at = flight.p * length;
    const point = route.getPointAtLength(at);
    const behind = route.getPointAtLength(Math.max(0, at - 1));
    const ahead = route.getPointAtLength(Math.min(length, at + 1));
    const heading = (Math.atan2(ahead.y - behind.y, ahead.x - behind.x) * 180) / Math.PI;
    plane.setAttribute("transform", `translate(${point.x.toFixed(1)} ${point.y.toFixed(1)}) rotate(${heading.toFixed(1)})`);
  };

  const seconds = { s: 0 };
  const loop = gsap.timeline({ paused: true, repeat: -1, defaults: { ease: "power2.out", immediateRender: false } });

  // Put the finished story away.
  loop
    .to(link, { opacity: 0, y: -6, duration: 0.3 }, HOLD)
    .set(tickMark, hidden(), HOLD + 0.3)
    .to(plays, { opacity: 0, scale: 0.4, transformOrigin: CENTRE, duration: 0.3, ease: "power2.in" }, HOLD)
    .to(plane, { opacity: 0, duration: 0.3 }, HOLD)
    .to(trail, undrawn({ duration: 0.45, ease: "power2.in" }), HOLD)
    .call(() => void (clockText.textContent = clock(0)), [], HOLD + 0.3);

  // Recording: the light, the clock, the face talking.
  loop
    .fromTo(rec, { opacity: 0, y: 6 }, { opacity: 1, y: 0, duration: 0.35 }, REC)
    .fromTo(
      seconds,
      { s: 0 },
      { s: RECORDED, duration: RECORDED, ease: "none", onUpdate: () => void (clockText.textContent = clock(seconds.s)) },
      REC,
    )
    .to(face, { y: -3, duration: 0.3, repeat: 15, yoyo: true, ease: "sine.inOut" }, REC + 0.05);

  // Pieces of the recording float up while it is made; the last one lands just after the stop.
  chunks.forEach((chunk, i) => {
    const run = { x: Number(chunk.dataset.dx ?? 0), y: Number(chunk.dataset.dy ?? 0) };
    for (let round = 0; round < 2; round++) {
      const at = REC + 0.25 + (round * chunks.length + i) * 0.8;
      loop
        .set(chunk, { x: 0, y: 0, opacity: 0, scale: 0.6, transformOrigin: CENTRE }, at)
        .to(chunk, { opacity: 1, scale: 1, duration: 0.2 }, at)
        .to(chunk, { x: run.x, y: run.y, duration: 1.2, ease: "power1.inOut" }, at)
        .to(chunk, { opacity: 0, duration: 0.25 }, at + 0.95);
    }
  });

  // Stop: the key is pressed, the light goes out, and the link is copied.
  loop
    .to(stop, { scale: 0.78, transformOrigin: CENTRE, duration: 0.09, ease: "power2.in" }, STOP)
    .to(stop, { scale: 1, duration: 0.3, ease: "back.out(3)" }, STOP + 0.09)
    .fromTo(burst, { opacity: 0, scale: 0.7, transformOrigin: CENTRE }, { opacity: 1, scale: 1.15, duration: 0.18 }, STOP + 0.05)
    .to(burst, { opacity: 0, duration: 0.25 }, STOP + 0.25)
    .to(rec, { opacity: 0, y: -6, duration: 0.2, ease: "power2.in" }, STOP + 0.1)
    .fromTo(link, { opacity: 0, y: 6 }, { opacity: 1, y: 0, duration: 0.3 }, COPIED)
    .fromTo(tickMark, hidden(), drawn({ duration: 0.35, ease: "power2.inOut" }), COPIED + 0.05);

  // The flight, its trail drawn behind it; each player lights up as the plane goes over.
  loop
    .set(plane, { opacity: 1 }, FLY)
    .fromTo(flight, { p: 0 }, { p: 1, duration: FLIGHT, ease: "power1.inOut", onUpdate: place }, FLY)
    .fromTo(trail, hidden(), drawn({ duration: FLIGHT, ease: "power1.inOut" }), FLY);
  plays.forEach((play, i) => {
    loop.fromTo(
      play,
      { opacity: 0, scale: 0.4, transformOrigin: CENTRE },
      { opacity: 1, scale: 1, duration: 0.45, ease: "back.out(2.6)" },
      FLY + FLIGHT * (PASSES[i] ?? 0.8),
    );
  });

  // Only while it can be seen.
  const watch = ScrollTrigger.create({
    trigger: root,
    start: "top bottom",
    end: "bottom top",
    onToggle: (self) => void (self.isActive ? loop.play() : loop.pause()),
  });
  if (watch.isActive) loop.play();

  return () => plane.setAttribute("transform", rest);
};

/** The chores are struck through one by one as the sentence scrolls up the screen. */
const chores: Scene = () => {
  const root = one("[data-scene='chores']");
  if (!root) return;
  const strikes = all("[data-strike]", root);
  const cross = gsap.timeline({ scrollTrigger: { trigger: root, start: "top 62%", end: "center 38%", scrub: 0.6 } });
  strikes.forEach((strike, i) => cross.fromTo(strike, hidden(), drawn({ duration: 1, ease: "power1.inOut" }), i * 0.85));
  const note = one("[data-note]", root);
  if (note) gsap.from(note, { opacity: 0, y: 20, duration: 1, ease: "expo.out", scrollTrigger: { trigger: root, start: "center 62%", once: true } });
  const float = one("[data-float]", root);
  if (float) gsap.fromTo(float, { yPercent: 14 }, { yPercent: -14, ease: "none", scrollTrigger: { trigger: root, start: "top bottom", end: "bottom top", scrub: true } });
};

/** What each storyboard frame plays once it comes into view. */
function frameStory(panel: HTMLElement, index: number): gsap.core.Timeline {
  const a = (name: string) => all<SVGElement>(`[data-a='${name}']`, panel);
  const story = gsap.timeline({ paused: true, defaults: { ease: "power3.out" } });
  const outline = one("[data-part='outline'] path", panel);
  if (outline) story.fromTo(outline, hidden(), drawn({ duration: 0.9, ease: "power2.inOut" }), 0);
  if (index === 0) {
    story
      .fromTo(a("tick"), hidden(), drawn({ duration: 0.3, stagger: 0.16 }), 0.35)
      .fromTo(a("cursor"), { x: 60, y: 46, opacity: 0 }, { x: 0, y: 0, opacity: 1, duration: 0.7 }, 0.6)
      .to(a("button"), { scale: 0.94, transformOrigin: CENTRE, duration: 0.1, yoyo: true, repeat: 1, ease: "power2.inOut" }, 1.3);
  } else if (index === 1) {
    story
      .fromTo(a("second"), { scale: 0, opacity: 0, transformOrigin: CENTRE }, { scale: 1, opacity: 1, duration: 0.4, stagger: 0.12, ease: "back.out(2.2)" }, 0.3)
      .fromTo(a("up"), hidden(), drawn({ duration: 0.5 }), 0.95)
      .fromTo(a("crash"), { scale: 0.6, rotate: -10, opacity: 0, transformOrigin: CENTRE }, { scale: 1, rotate: 0, opacity: 1, duration: 0.7, ease: "back.out(1.8)" }, 1)
      .fromTo(a("note"), hidden(), drawn({ duration: 0.45 }), 1.4);
  } else if (index === 2) {
    story
      .fromTo(a("stop"), { scale: 0.86, transformOrigin: CENTRE }, { scale: 1, duration: 0.5, ease: "back.out(3)" }, 0.3)
      .fromTo(a("burst"), { opacity: 0, scale: 0.7, transformOrigin: CENTRE }, { opacity: 1, scale: 1, duration: 0.3 }, 0.35)
      .fromTo(a("arrow"), hidden(), drawn({ duration: 0.35 }), 0.5)
      .fromTo(a("chip"), { opacity: 0, scale: 0.7, transformOrigin: CENTRE }, { opacity: 1, scale: 1, duration: 0.45, ease: "back.out(2)" }, 0.68)
      .fromTo(a("hand"), { rotation: 0, transformOrigin: "50% 100%" }, { rotation: 64.8, duration: 0.6, ease: "power2.out" }, 0.5)
      .fromTo(a("time"), { opacity: 0, y: 8 }, { opacity: 1, y: 0, duration: 0.4 }, 0.9);
  } else {
    story
      .fromTo(a("reader"), { x: -24, opacity: 0 }, { x: 0, opacity: 1, duration: 0.8 }, 0.3)
      .fromTo(a("device"), { scale: 0.6, opacity: 0, transformOrigin: CENTRE }, { scale: 1, opacity: 1, duration: 0.5, stagger: 0.14, ease: "back.out(2)" }, 0.5);
  }
  return story;
}

/**
 * How it works. Wide: the section holds still while the four frames slide past, the arrows between
 * them drawing as they go, each frame playing its story as it arrives. Narrow: they stack, and each
 * plays as it scrolls into view.
 */
const how: Scene = ({ wide }) => {
  const root = one("[data-scene='how']");
  const track = one("[data-how='track']", root ?? document);
  if (!root || !track) return;
  const panels = all("[data-how='panel']", root);
  const stories = panels.map((panel, i) => frameStory(panel, i));

  if (!wide) {
    panels.forEach((panel, i) => ScrollTrigger.create({ trigger: panel, start: "top 72%", once: true, onEnter: () => void stories[i]!.play() }));
    return;
  }

  root.setAttribute("data-rail", "");
  const distance = () => Math.max(0, track.scrollWidth - document.documentElement.clientWidth);
  const slide = gsap.to(track, {
    x: () => -distance(),
    ease: "none",
    scrollTrigger: { trigger: root, start: "top top", end: () => `+=${distance()}`, pin: true, scrub: 0.8, invalidateOnRefresh: true, anticipatePin: 1 },
  });
  panels.forEach((panel, i) => {
    const play = () => void stories[i]!.play();
    if (i === 0) ScrollTrigger.create({ trigger: root, start: "top 55%", once: true, onEnter: play });
    else ScrollTrigger.create({ trigger: panel, containerAnimation: slide, start: "left 72%", once: true, onEnter: play });
  });
  for (const link of all("[data-how='link'] path:first-child", root)) {
    gsap.fromTo(
      link,
      hidden(),
      drawn({ ease: "none", scrollTrigger: { trigger: link.parentElement, containerAnimation: slide, start: "left 92%", end: "right 62%", scrub: true } }),
    );
  }
  return () => root.removeAttribute("data-rail");
};

/**
 * The points under a big drawing (live streaming, editing): they rise in together the first time
 * they come into view, and their small drawings draw themselves.
 */
function points(root: Element) {
  const items = all("[data-point]", root);
  const list = items[0]?.parentElement;
  if (!list) return;
  gsap
    .timeline({ scrollTrigger: { trigger: list, start: "top 85%", once: true } })
    .fromTo(items, { opacity: 0, y: 22 }, { opacity: 1, y: 0, duration: 0.8, ease: "expo.out", stagger: 0.09 }, 0)
    .fromTo(all("[data-line]", list), hidden(), drawn({ duration: 0.8, ease: "power2.inOut", stagger: 0.05 }), 0.15);
}

/**
 * Live streaming, told as the drawing scrolls up the screen: the studio is drawn and filled in, the
 * platforms for this stream come in and are ticked, "Go live" is pressed and the light comes on, the
 * stream runs out to each platform and arrives in its shape (wide or tall), and the chat fills up.
 * Tied to the scroll, so reading slower draws slower. The drawing is made twice (wide and tall, one
 * hidden by CSS); each tells the same story in the same order (the tall one has a second route
 * line, so its stream arrives a moment later).
 */
const live: Scene = () => {
  const root = one("[data-scene='live']");
  const stage = one("[data-l='stage']", root ?? document);
  if (!root || !stage) return;
  const story = gsap.timeline({ scrollTrigger: { trigger: stage, start: "top 82%", end: "bottom 58%", scrub: 0.6 } });
  for (const svg of all<SVGSVGElement>(":scope > svg", stage)) {
    const part = (name: string) => all(`[data-l='${name}']`, svg);
    const go = part("go");
    const routes = part("route");
    const out = 3.1 + routes.length * 0.45;
    story
      .fromTo(all("[data-l='studio'] [data-line]", svg), hidden(), drawn({ duration: 1.2, ease: "power1.inOut", stagger: 0.02 }), 0)
      .fromTo(all("[data-l='studio'] path:not([data-line])", svg), { opacity: 0 }, { opacity: 1, duration: 0.8, ease: "none" }, 0.3)
      .fromTo(part("words"), { opacity: 0 }, { opacity: 1, duration: 0.5, ease: "none" }, 0.5)
      .fromTo(part("face"), { opacity: 0, scale: 0.6, transformOrigin: CENTRE }, { opacity: 1, scale: 1, duration: 0.6, ease: "back.out(2)" }, 0.7)
      .fromTo(go, { opacity: 0, scale: 0.8, transformOrigin: CENTRE }, { opacity: 1, scale: 1, duration: 0.4, ease: "back.out(2)" }, 0.9)
      .fromTo(part("chip"), { opacity: 0, x: -18 }, { opacity: 1, x: 0, duration: 0.45, ease: "power2.out", stagger: 0.15 }, 1.2)
      .fromTo(part("tick"), hidden(), drawn({ duration: 0.35, ease: "power2.out", stagger: 0.3 }), 1.7)
      .fromTo(
        go,
        { scale: 1, transformOrigin: CENTRE },
        { scale: 0.86, duration: 0.14, yoyo: true, repeat: 1, ease: "power2.inOut", immediateRender: false },
        2.8,
      )
      .fromTo(part("dot"), { opacity: 0 }, { opacity: 1, duration: 0.15, ease: "none" }, 3)
      .fromTo(routes, hidden(), drawn({ duration: 0.45, ease: "none", stagger: 0.45 }), 3.1)
      .fromTo(part("branch"), hidden(), drawn({ duration: 0.5, ease: "power1.out", stagger: 0.08 }), out)
      .fromTo(part("arrow"), hidden(), drawn({ duration: 0.2, ease: "none", stagger: 0.08 }), out + 0.5)
      .fromTo(part("out"), { opacity: 0, scale: 0.4, transformOrigin: CENTRE }, { opacity: 1, scale: 1, duration: 0.35, ease: "back.out(2.2)", stagger: 0.12 }, out + 0.6)
      .fromTo(part("chat"), { opacity: 0, y: 12 }, { opacity: 1, y: 0, duration: 0.4, ease: "power2.out", stagger: 0.28 }, out + 0.8);
  }
  points(root);
};

/**
 * Editing, told as the drawing scrolls up: the editor is drawn, her video and the timeline come in,
 * the playhead runs while the caption lights a word at a time and what she says is written out, the
 * "um" is struck through, its moment on the timeline is cut away and the rest closes up, and then
 * the tall cut is made, exported and sent to Shorts and Reels. Tied to the scroll. On a phone the
 * two pieces stack, and the tall cut's part of the story comes as it reaches the screen.
 */
const edit: Scene = () => {
  const root = one("[data-scene='edit']");
  const board = one("[data-e='board']", root ?? document);
  if (!root || !board) return;
  const part = (name: string) => all(`[data-e='${name}']`, board);
  const [rest] = all<SVGGElement>("[data-e='rest']", board);
  const [litBefore] = part("lit-before");
  const story = gsap.timeline({ scrollTrigger: { trigger: board, start: "top 80%", end: "bottom 55%", scrub: 0.6 } });

  // The window, and her on camera.
  story
    .fromTo(all("[data-e='frame'] [data-line]", board), hidden(), drawn({ duration: 1, ease: "power1.inOut", stagger: 0.04 }), 0)
    .fromTo(all("[data-e='frame'] path:not([data-line])", board), { opacity: 0 }, { opacity: 1, duration: 0.7, ease: "none" }, 0.2)
    .fromTo([...part("words"), ...part("export")], { opacity: 0 }, { opacity: 1, duration: 0.5, ease: "none" }, 0.4)
    .fromTo(all("[data-e='face'] image", board), { opacity: 0, y: 60 }, { opacity: 1, y: 0, duration: 0.7, ease: "back.out(1.4)" }, 0.6);

  // The clips are laid down (the rest still apart from the moment that will be cut), and she talks:
  // the playhead runs, the caption lights each word, and what she says is written out.
  story
    .fromTo(part("clip"), { clipPath: "inset(-15% 100% -15% -3%)" }, { clipPath: "inset(-15% -3% -15% -3%)", duration: 0.7, ease: "power2.out", stagger: 0.05 }, 0.8)
    .fromTo(part("piece"), { opacity: 0 }, { opacity: 1, duration: 0.4, ease: "none" }, 0.9)
    .fromTo(part("playhead"), { x: -124 }, { x: 0, duration: 1.6, ease: "none" }, 1)
    .fromTo(part("caption"), { opacity: 0 }, { opacity: 1, duration: 0.3, ease: "none" }, 1)
    .fromTo(part("lit"), { opacity: 0 }, { opacity: 1, duration: 0.15, ease: "none" }, 1.8)
    .fromTo(part("said"), { opacity: 0, y: 10 }, { opacity: 1, y: 0, duration: 0.4, ease: "power2.out", stagger: 0.35 }, 1.1);
  if (litBefore) {
    story
      .fromTo(litBefore, { opacity: 0 }, { opacity: 1, duration: 0.15, ease: "none" }, 1.05)
      .fromTo(litBefore, { opacity: 1 }, { opacity: 0, duration: 0.15, ease: "none", immediateRender: false }, 1.8);
  }

  // The edit: "um" struck, its moment cut out, the rest closing up behind it.
  story
    .fromTo(part("strike"), hidden(), drawn({ duration: 0.4, ease: "power2.inOut" }), 2.7)
    .fromTo(part("piece"), { opacity: 1 }, { opacity: 0, duration: 0.35, ease: "none", immediateRender: false }, 3);
  if (rest) story.fromTo(rest, { x: Number(rest.dataset.shift ?? 0) }, { x: 0, duration: 0.5, ease: "power2.inOut" }, 3.2);

  // The tall cut: drawn, filled, her face kept in it, exported and sent.
  story
    .fromTo(all("[data-e='tall'] [data-line]", board), hidden(), drawn({ duration: 0.8, ease: "power2.inOut" }), 3.8)
    .fromTo(all("[data-e='tall'] path:not([data-line])", board), { opacity: 0 }, { opacity: 1, duration: 0.5, ease: "none" }, 3.9)
    .fromTo(all("[data-e='tall-face'] image", board), { opacity: 0, y: 60 }, { opacity: 1, y: 0, duration: 0.7, ease: "back.out(1.4)" }, 4)
    .fromTo(part("tall-caption"), { opacity: 0, y: 8 }, { opacity: 1, y: 0, duration: 0.35, ease: "power2.out" }, 4.3)
    .fromTo(part("export"), { scale: 1, transformOrigin: CENTRE }, { scale: 0.88, duration: 0.14, yoyo: true, repeat: 1, ease: "power2.inOut" }, 4.6)
    .fromTo(part("chip"), { opacity: 0, x: -12 }, { opacity: 1, x: 0, duration: 0.4, ease: "power2.out", stagger: 0.2 }, 4.8)
    .fromTo(part("tick"), hidden(), drawn({ duration: 0.3, ease: "power2.out", stagger: 0.25 }), 5);

  points(root);
};

/** The wall of faces: each colour wipes up, its outline draws, and the person pops up into it. */
const who: Scene = () => {
  const root = one("[data-scene='who']");
  const grid = one("ul", root ?? document);
  if (!root || !grid) return;
  const wall = gsap.timeline({ scrollTrigger: { trigger: grid, start: "top 80%", once: true } });
  all("[data-who='person']", root).forEach((person, i) => {
    const at = i * 0.08;
    const fill = one("[data-part='fill']", person);
    const outline = one("[data-part='outline'] path", person);
    const face = one("[data-who='face']", person);
    if (fill) wall.fromTo(fill, { clipPath: "inset(100% 0% 0% 0%)" }, { clipPath: "inset(0% 0% 0% 0%)", duration: 0.9, ease: "expo.out" }, at);
    if (outline) wall.fromTo(outline, hidden(), drawn({ duration: 1, ease: "power2.inOut" }), at);
    if (face) wall.fromTo(face, { yPercent: 40, opacity: 0 }, { yPercent: 0, opacity: 1, duration: 0.9, ease: "back.out(1.5)" }, at + 0.25);
    wall.fromTo(all("h3, p", person), { y: 14, opacity: 0 }, { y: 0, opacity: 1, duration: 0.7, stagger: 0.06, ease: "power2.out" }, at + 0.35);
  });
};

/** The conversation: the playhead runs with the scroll, and each comment pops up at its moment. */
const comments: Scene = () => {
  const root = one("[data-scene='comments']");
  if (!root) return;
  const player = one("[data-c='player']", root);
  const head = one<SVGGElement>("[data-c='head']", root);
  const progress = one<SVGPathElement>("[data-c='progress']", root);
  const time = one<SVGTextElement>("[data-c='time']", root);
  if (!player || !head || !progress || !time) return;
  const total = Number(time.dataset.total);
  const span = Number(head.dataset.span);
  const length = playerClock(total);
  const at = { t: 0 };
  const play = gsap.timeline({ scrollTrigger: { trigger: player, start: "top 78%", end: "bottom 42%", scrub: 0.6 } });
  play
    .fromTo(at, { t: 0 }, { t: total, duration: total, ease: "none", onUpdate: () => void (time.textContent = `${playerClock(at.t)} / ${length}`) }, 0)
    .fromTo(head, { x: -span }, { x: 0, duration: total, ease: "none" }, 0)
    .fromTo(progress, hidden(), drawn({ duration: total, ease: "none" }), 0);
  for (const pin of all<SVGGElement>("[data-c='pin']", root)) {
    const moment = Number(pin.dataset.at);
    play.fromTo(pin, { scale: 0.7, transformOrigin: CENTRE }, { scale: 1.3, duration: 8, yoyo: true, repeat: 1, ease: "power2.out" }, Math.max(0, moment - 8));
  }
  for (const bubble of all("[data-c='bubble']", root)) {
    const moment = Number(bubble.dataset.at);
    play.fromTo(bubble, { opacity: 0, scale: 0.8, y: 12, transformOrigin: "10% 100%" }, { opacity: 1, scale: 1, y: 0, duration: 16, ease: "back.out(2)" }, moment);
  }
};

/** The board: someone sprints across as it arrives, and each line is ticked off in chalk. */
const measured: Scene = () => {
  const root = one("[data-scene='measured']");
  const list = one("ul", root ?? document);
  if (!root || !list) return;
  const runner = one("[data-m='runner']", root);
  if (runner) {
    gsap.fromTo(
      runner,
      { x: () => -root.clientWidth },
      { x: 0, ease: "none", scrollTrigger: { trigger: root, start: "top bottom", end: "top top", scrub: 0.4, invalidateOnRefresh: true } },
    );
  }
  gsap
    .timeline({ scrollTrigger: { trigger: list, start: "top 78%", once: true } })
    .fromTo(all("[data-m='item']", root), { opacity: 0, y: 26 }, { opacity: 1, y: 0, duration: 0.9, ease: "expo.out", stagger: 0.1 }, 0)
    .fromTo(all("[data-m='tick']", root), hidden(), drawn({ duration: 0.45, ease: "power2.out", stagger: 0.12 }), 0.35);
};

/**
 * The library's three frames, each the first time it comes into view: its colour wipes up, its lines
 * draw and the things drawn fill in, then the people and parts in it pop in and its words follow.
 */
const library: Scene = () => {
  const root = one("[data-scene='library']");
  if (!root) return;
  for (const card of all("[data-lib='card']", root)) {
    const build = gsap.timeline({ scrollTrigger: { trigger: card, start: "top 84%", once: true } });
    // The drawings differ (only the course has lesson rows, say): a step is added only where the
    // card has something for it, as GSAP warns about a tween with nothing to move.
    const step = (targets: Element[], from: gsap.TweenVars, to: gsap.TweenVars, at: number) => {
      if (targets.length) build.fromTo(targets, from, to, at);
    };
    step(all("[data-lib='fill']", card), { clipPath: "inset(100% 0% 0% 0%)" }, { clipPath: "inset(0% 0% 0% 0%)", duration: 0.9, ease: "expo.out" }, 0);
    step(all("[data-line]", card), hidden(), drawn({ duration: 1, ease: "power2.inOut", stagger: 0.04 }), 0.1);
    // The fills of the shapes being drawn (the monitor, the phone, the course page).
    step(all(":scope > svg > g:not([data-lib]) > path:not([data-line])", card), { opacity: 0 }, { opacity: 1, duration: 0.5, ease: "none" }, 0.3);
    step(all("[data-lib='pop']", card), { opacity: 0, scale: 0.7, transformOrigin: CENTRE }, { opacity: 1, scale: 1, duration: 0.5, ease: "back.out(2)", stagger: 0.08 }, 0.6);
    step(all("[data-lib='row']", card), { opacity: 0, x: -10 }, { opacity: 1, x: 0, duration: 0.4, ease: "power2.out", stagger: 0.12 }, 0.7);
    step(all(":scope > svg > text", card), { opacity: 0 }, { opacity: 1, duration: 0.5, ease: "none" }, 0.8);
    step(all(":scope > h3, :scope > p", card), { y: 14, opacity: 0 }, { y: 0, opacity: 1, duration: 0.7, stagger: 0.06, ease: "power2.out" }, 0.35);
  }
};

/** Everyone stands up into the last section, from the middle outwards, as the page reaches its end. */
const closing: Scene = () => {
  const root = one("[data-scene='closing']");
  if (!root) return;
  gsap.fromTo(
    all("[data-close='person']", root),
    { yPercent: 102 },
    { yPercent: 0, ease: "power2.out", stagger: { each: 0.1, from: "center" }, scrollTrigger: { trigger: root, start: "top 65%", end: "bottom bottom", scrub: 0.8 } },
  );
};

/**
 * The pinned storyboard comes first: its pin adds scroll length to the page, and every trigger
 * worked out after it then counts that length. The headings of every section come next, then the
 * other sections in page order.
 */
export const scenes: Scene[] = [how, headings, hero, chores, live, edit, who, comments, library, measured, closing];
