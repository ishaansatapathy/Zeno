// The drawings the site uses: Open Peeps and Open Doodles, both by Pablo Stanley and in the public
// domain (see art/CREDITS.md). Imported, not read from disk, so each becomes a hashed file under
// /_next/static that browsers cache for good.

import type { StaticImageData } from "next/image";

import clumsy from "@/art/doodles/clumsy.svg";
import levitate from "@/art/doodles/levitate.svg";
import meditating from "@/art/doodles/meditating.svg";
import reading from "@/art/doodles/reading.svg";
import sprintingChalk from "@/art/doodles/sprinting-chalk.svg";
import peep1 from "@/art/peeps/peep-1.svg";
import peep5 from "@/art/peeps/peep-5.svg";
import peep6 from "@/art/peeps/peep-6.svg";
import peep10 from "@/art/peeps/peep-10.svg";
import peep14 from "@/art/peeps/peep-14.svg";
import peep16 from "@/art/peeps/peep-16.svg";
import peep24 from "@/art/peeps/peep-24.svg";
import peep32 from "@/art/peeps/peep-32.svg";
import peep34 from "@/art/peeps/peep-34.svg";
import peep39 from "@/art/peeps/peep-39.svg";
import peep57 from "@/art/peeps/peep-57.svg";
import peep61 from "@/art/peeps/peep-61.svg";
import peep87 from "@/art/peeps/peep-87.svg";
import peep92 from "@/art/peeps/peep-92.svg";
import standing1 from "@/art/peeps/standing-1.svg";
import standing5 from "@/art/peeps/standing-5.svg";
import standing12 from "@/art/peeps/standing-12.svg";
import standing16 from "@/art/peeps/standing-16.svg";
import standing17 from "@/art/peeps/standing-17.svg";
import standing22 from "@/art/peeps/standing-22.svg";
import standing25 from "@/art/peeps/standing-25.svg";
import standing21 from "@/art/peeps/standing-21.svg";

const art = (x: unknown) => x as StaticImageData;

/** Busts, 240 by 324: head and shoulders, white where the skin and clothes are. */
export const peeps = {
  /** Bun, big smile, hands on hips. Talks to the camera in the hero. */
  "peep-14": art(peep14),
  /** Curly hair, striped top, holding a phone. */
  "peep-57": art(peep57),
  /** Bald, glasses and a beard, holding a phone. */
  "peep-10": art(peep10),
  /** Braids and glasses, holding a phone. */
  "peep-39": art(peep39),
  /** Grey bob and round glasses. */
  "peep-1": art(peep1),
  /** Turban, grinning. */
  "peep-5": art(peep5),
  /** Hijab and glasses, arms crossed. */
  "peep-6": art(peep6),
  /** Bun, hand at the chin, thinking. */
  "peep-16": art(peep16),
  /** Bandana, beard, striped top. */
  "peep-24": art(peep24),
  /** Big afro, glasses, holding a phone. */
  "peep-32": art(peep32),
  /** Hat, holding a mug. */
  "peep-34": art(peep34),
  /** Long hair, lightning-bolt top. */
  "peep-61": art(peep61),
  /** Bob and glasses. */
  "peep-87": art(peep87),
  /** Curly hair, glasses and a beard, buttoned shirt. */
  "peep-92": art(peep92),
} as const;

/** Whole people standing, drawn to one scale; each file is as tall as the person in it. */
export const standing = [
  art(standing1),
  art(standing5),
  art(standing12),
  art(standing16),
  art(standing17),
  art(standing22),
  art(standing25),
  art(standing21),
] as const;

/** Open Doodles, 1024 by 768, recoloured into the site's palette (art/sources.json). */
export const doodles = {
  /** Floating on her back, eyes closed: nothing left to wait for. */
  levitate: art(levitate),
  /** Cross-legged behind a book. */
  reading: art(reading),
  /** Papers flying everywhere. */
  clumsy: art(clumsy),
  /** Sitting cross-legged, calm. */
  meditating: art(meditating),
  /** Running flat out, drawn in chalk for the dark board. */
  sprintingChalk: art(sprintingChalk),
} as const;

export type PeepName = keyof typeof peeps;
export type DoodleName = keyof typeof doodles;
