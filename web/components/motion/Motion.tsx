"use client";

import gsap from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import { SplitText } from "gsap/SplitText";
import Lenis from "lenis";
import { useEffect } from "react";

import { scenes } from "./scenes";

gsap.registerPlugin(ScrollTrigger, SplitText);

/**
 * Everything on the page that moves with the scroll, started once the page is running.
 *
 * Only for people who have not asked for reduced motion, and switched off live if they do: then
 * every animation is reverted, which puts each element back exactly as the server drew it (every
 * drawing finished, every word in place). The sections themselves are plain server-rendered HTML;
 * this attaches to them by their data-scene and data-* hooks.
 *
 * Lenis eases wheel and trackpad scrolling only. The page still scrolls natively underneath, so
 * keyboard, scroll bars, find-in-page and focus behave as usual.
 */
export function Motion() {
  useEffect(() => {
    const stopHeader = followHeader();
    const mm = gsap.matchMedia();
    // "wide" is room for the storyboard rail. Its frames are sized from the height too, so a window
    // under 560px tall would make them smaller than about 300px; such a window gets the stacked frames.
    mm.add({ motion: "(prefers-reduced-motion: no-preference)", wide: "(min-width: 1000px) and (min-height: 560px)" }, (context) => {
      const { motion, wide } = context.conditions as { motion: boolean; wide: boolean };
      if (!motion) return;

      const lenis = new Lenis({ lerp: 0.11, anchors: true, autoRaf: false });
      lenis.on("scroll", ScrollTrigger.update);
      const tick = (time: number) => lenis.raf(time * 1000);
      gsap.ticker.add(tick);
      // Lenis runs on GSAP's clock. After a stalled frame, lag smoothing would hold that clock back
      // and delay the scroll; Lenis's readme turns it off "to prevent any delay in scroll animations".
      gsap.ticker.lagSmoothing(0);

      const cleanups = scenes.map((scene) => scene({ wide }));

      // Lines and heights change when the fonts arrive; measure again then.
      let live = true;
      void document.fonts?.ready.then(() => {
        if (live) ScrollTrigger.refresh();
      });

      return () => {
        live = false;
        for (const cleanup of cleanups) cleanup?.();
        gsap.ticker.remove(tick);
        gsap.ticker.lagSmoothing(500, 33); // GSAP's own default
        lenis.destroy();
      };
    });
    return () => {
      mm.revert();
      stopHeader();
    };
  }, []);
  return null;
}

/**
 * The header slides away while reading down and comes back on the way up; it also marks when the
 * page has moved at all (for the line under it). Not motion as such, so it runs for everyone; with
 * reduced motion the slide is simply instant.
 */
function followHeader(): () => void {
  const header = document.querySelector<HTMLElement>("[data-header]");
  if (!header) return () => {};
  let last = window.scrollY;
  let queued = false;
  const update = () => {
    queued = false;
    const y = window.scrollY;
    header.toggleAttribute("data-scrolled", y > 8);
    if (Math.abs(y - last) < 6) return;
    header.toggleAttribute("data-hidden", y > last && y > 320);
    last = y;
  };
  const onScroll = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(update);
  };
  update();
  window.addEventListener("scroll", onScroll, { passive: true });
  return () => window.removeEventListener("scroll", onScroll);
}
