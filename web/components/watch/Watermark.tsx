"use client";

import { useEffect, useState } from "react";

import s from "./watch.module.css";

const SPOTS = ["top-left", "top-right", "bottom-right", "bottom-left"] as const;

/**
 * The viewing's mark over the video (who is watching, and the viewing's code). It moves to the next
 * corner every 25 seconds, so a recording of the screen cannot simply crop it out.
 */
export function Watermark({ text }: { text: string }) {
  const [spot, setSpot] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setSpot((now) => (now + 1) % SPOTS.length), 25_000);
    return () => clearInterval(timer);
  }, []);
  return (
    <div aria-hidden="true" className={s.watermark} data-spot={SPOTS[spot]}>
      {text}
    </div>
  );
}
