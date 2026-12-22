# Web app

`web/` is Zeno's website, rebuilt from scratch in December 2026. So far: the public landing page,
the account screens (sign-up and sign-in with email or Google, email confirmation, password reset)
and the signed-in frame with the library and each recording's page. The share page, the player, settings and the rest of
the signed-in app come back one at a time, in the same design. The previous app is in git history
(last in `d5944c5`); what it promised, screen by screen, is kept in [web-v1.md](web-v1.md) as the
behaviour to rebuild against.

The page describes Zeno as plan v2 has it once every month of it is done (`docs/DAILY_PLAN.md`,
`docs/studio-design.md`): the extension and the desktop studio for Windows and Mac, live streaming,
the editor, meetings and courses, all as things that exist. Most of that is not built yet, so this
site must not replace the first one until it is: the studio, live streaming, the editor and
meetings, and the screens the page links to. Until then every share link (`/s/<code>`) leads to a
page that does not exist yet, and so do the signed-in app's places other than the library (Studio,
Live, Meetings, Courses, Team, Admin, Settings).

## The page

`app/page.tsx` puts the sections in the order a visitor's questions come:

| Section | Component (`components/landing/`) | What it shows |
| --- | --- | --- |
| Hero | `Hero.tsx`, `HeroScene.tsx` | The headline, and a drawing: a lesson recorded, the link copied, a paper plane carrying it to three viewers. Under the buttons, a note on live streaming with a blinking LIVE badge, leading to its section |
| The chores | `Chores.tsx` | The four jobs that come after recording, struck through |
| How it works | `HowItWorks.tsx`, `HowDrawings.tsx` | A storyboard in four frames: pick, talk, stop, they watch |
| Live streaming | `Live.tsx` | On a sky band, the Zeno studio live: the stream going to the three platforms ticked for it (YouTube and Twitch wide, Instagram tall) and one chat; then four points |
| Editing | `Edit.tsx` | The Zeno editor: the transcript with "um" struck through and that moment cut from the timeline, the caption lit a word at a time, and beside it the same video cut tall for Shorts and Reels; then four points |
| Who it's for | `WhoFor.tsx` | Eight people, one line each |
| Comments | `Comments.tsx` | A player with comments pinned to the second they are about |
| The library | `Library.tsx` | Three frames: the desktop studio with a phone joining as its camera, a call recorded into the library, a course with its lessons locked until it is bought |
| What we measured | `Measured.tsx` | Six numbers, each from a test |
| Questions | `Faq.tsx` | Nine answers, each a `<details>` |
| Closing | `Closing.tsx` | One more way in, and a crowd standing on a line |

`Points.tsx` is the list of four points, each with a small drawing, under the live and editing
drawings.

Every word is in `content/landing.ts`. It describes the finished product in the present tense:
nothing on the page is called planned, next or coming, and nothing is drawn as unbuilt (a browser
test checks every word a visitor can reach). It promises only what plan v2 does, and nothing
from its cut list: no meetings beyond six people, 4K, AI-chosen highlight clips, chat from X or
Instagram, or virtual cameras. X is not named; "anywhere that gives you a stream key" covers it. The
numbers are the exception to the present tense: each is measured today, and its source is named next
to it (`docs/extension.md`, `docs/backend.md`, `README.md`). Nothing is tied to one country or one
currency; the course in the drawing has a Buy button, not a price.

Live streaming gets the most room after the hero: the note under the hero's buttons, its own section
straight after How it works, a link in the header and an answer in Questions. Its drawing is made
twice, wide (1200 × 496) and tall (400 × 618) below 760 px, so the platforms stay readable on a
phone. The editor is drawn as two pieces, the window (560 × 440) and the tall cut (240 × 440), side
by side from 760 px so they come out the same height, and one above the other below that.

The header's four section links show from 60em, which is 960 px at the default text size, where
100 px are left to spare (measured with these labels; 127 px at 1200 px with 20 px text). The
breakpoint is in ems so that a reader who sets larger text keeps the same margin. Under it, the page
is the menu and the header keeps Sign in and Get started.

## The look

- **Paper and ink.** A grey board for the page (`--paper`), lighter sheets for frames (`--sheet`), and
  one ink for type and lines. Colour (butter, sky, lilac, sage, blush) appears only inside frames,
  never on type. The tokens are in `app/globals.css`.
- **Two typefaces**, both under the SIL Open Font License, self-hosted through `next/font/local` from
  the `@fontsource-variable` packages, so they are preloaded and never fetched from a third party.
  Shantell Sans (Shantell Martin) letters the headings; its bounce axis (`BNCE`) settles the hero's
  letters as they arrive. Atkinson Hyperlegible Next (Braille Institute) sets everything that is read
  for longer than a heading. Upright and Latin only, since both files are preloaded on every page.
- **Drawn people.** Open Peeps and Open Doodles by Pablo Stanley, in the public domain (CC0). The peeps
  are black ink on white, shown as images and multiplied onto the frame behind them
  (`mix-blend-mode: multiply`), so their white takes that frame's colour without recoloured copies of
  the files. Two of them must therefore not overlap. The doodles come in a loud pink the palette does
  not have, so they are recoloured when they are vendored (see [Illustrations](#illustrations)).
- **Hand-drawn frames, lines and diagrams.** Drawn with rough.js on the server, each with a fixed seed
  (`lib/sketch.ts`, `components/sketch/`), so the page always draws the same wobble and rough.js never
  reaches the browser. A line that draws itself on has `pathLength="1"` and a dash of 1 (with a gap
  of 2), so its dash offset runs from 1 (hidden) to 0 (drawn) whatever its real length.

## Motion

The server sends every section finished: each drawing complete, each word in place, every chore
struck through, every comment shown. That is what someone who asks for reduced motion sees, and what
anyone sees before the JavaScript runs, or if it never does. Motion takes the finished page apart and
puts it back together as you read. Nothing on the page needs it to be read.

There are two layers:

- **CSS, from the first paint.** The headline rises line by line and the hero drawing draws itself
  once; the note on live streaming rises after the buttons, its signal waves pulsing and its LIVE
  light blinking. Outlines boil
  (each line has three drawings that take turns), the recording lights blink, and a few people shift
  their weight now and then.
- **GSAP, once the page runs** (`components/motion/`). `Motion.tsx` works inside `gsap.matchMedia()`:
  it starts Lenis on GSAP's clock, and then the scenes in `scenes.ts`, one per section. Each scene
  finds its section by `data-scene` and its parts by the `data-*` attributes the server rendered; a
  missing part means the scene does nothing. ScrollTrigger and SplitText are the only plugins.

| Section | With motion |
| --- | --- |
| Every heading | Each line rises into its own mask (SplitText), then the sentence under it follows |
| Hero | A loop that plays only while it is on screen: hold the finished drawing, put it away, record five seconds (the clock runs, pieces float up to the cloud), stop, the link is copied 0.18 s later (as measured), and the plane carries it to the three viewers, whose players light up as it passes. Each round ends the way the next begins, so there is no seam |
| The chores | Struck through one by one as the sentence scrolls up, tied to the scroll |
| How it works | On a screen at least 1000 × 560: the section holds still while the four frames slide past, the arrows between them drawing with the scroll, and each frame plays its story as it arrives. Smaller, the frames stack and each plays as it comes into view (the rail sizes frames by height too, and shorter windows would make them unreadably small) |
| Live streaming | Tied to the scroll: the studio draws itself and fills in, the platforms for this stream come in and are ticked, Go live is pressed and the light comes on, the stream runs out to each platform and arrives in its shape (wide or tall), and the chat fills. Then the four points below rise in |
| Editing | Tied to the scroll: the editor draws itself and her video rises into it, the clips are laid on the timeline, the playhead runs while the caption lights a word at a time and the transcript is written out, "um" is struck through, its moment fades from the timeline and the rest closes up, then the tall cut is drawn, Export is pressed and Shorts and Reels are ticked. Then the four points below rise in |
| Who it's for | Each colour wipes up, its outline draws, and the person pops up into it |
| Comments | The playhead follows the scroll, and each comment appears at its second |
| The library | Each frame as it arrives: its colour wipes up, its lines draw and its shapes fill in, the people and parts pop in, the lessons slide in, and its words follow |
| What we measured | Someone sprints across the board, and each line is ticked off in chalk |
| Closing | Everyone stands up into the section, from the middle outwards |

**Reduced motion** stops both layers. A CSS rule turns off every animation and transition, and the
`matchMedia` context reverts every tween, trigger and split, which puts each element back exactly as
the server drew it. Lenis does not start. Switching the setting while the page is open takes effect
at once, and so does a window crossing the rail's size.

**Lenis** eases wheel and trackpad scrolling only. The page still scrolls natively underneath, so the
keyboard, scroll bars, find-in-page and in-page links behave as usual. The header slides away while
reading down and comes back on the way up, or as soon as anything in it has keyboard focus.

**What bit while building the scenes.** Each has a comment in the code where it matters.

- GSAP rounds px values to whole pixels unless a tween says `autoRound: false`. A dash offset going
  from 1 to 0 then jumps instead of drawing. Use `hidden()`, `drawn()` and `undrawn()` in `scenes.ts`.
  It cannot be a global default: GSAP would then animate "autoRound" as a property of plain objects.
- GSAP puts an SVG element's transform origin into the transform itself. A part that GSAP scales or
  turns must not also carry CSS `transform-box` or `transform-origin`, or it wanders as it animates.
- A repeating timeline rewinds every part to where its first tween started. A loop has to end the way
  it begins.
- ScrollTrigger runs no callbacks while it refreshes, so a trigger that is already active when it is
  made has to be checked by hand (`if (watch.isActive) loop.play()`).
- The pinned storyboard is made first: its pin adds scroll length, which every later trigger counts.
- A tween with nothing to move makes GSAP warn ("GSAP target not found"), twice for a `fromTo`. The
  library's frames hold different parts (only the course has lessons), so its scene adds a step only
  where a frame has something for it. The browser tests count console warnings as failures.
- A person rising into a clipped frame (her face into the editor's video) is moved by itself, not
  with the group that carries the clip, or the clip moves with her.
- A hidden line (dash offset 1) once showed a dot at its end: with a gap as long as the dash, the
  next dash began exactly where the line ends, and the round cap drew that zero-length dash as a
  dot. Every drawn-on line now has `stroke-dasharray: 1 2`, a gap longer than the line.
- CSS `clip-path: inset()` on an SVG element is measured from its fill box, which leaves out the
  stroke, so a clip wiped in to `inset(0)` would lose half its outline. The timeline's clips wipe to
  a slightly negative inset.
- An element screenshot scrolls the element into view first, so a scene tied to the scroll, shot
  that way, shows a later moment than the scroll position being checked. Check those with a
  screenshot of the viewport.
- CSS Modules are pure here: every selector needs a local class (`.scene [data-boil]`, not
  `[data-boil]`).

**Licences.** GSAP is not open source. It is free, commercial use included, under GreenSock's standard
"no charge" licence (<https://gsap.com/standard-license>). Webflow owns GSAP and can change those terms.
The licence forbids using GSAP in no-code tools for building animations that compete with Webflow, and
removing GSAP's notices. The production build drops the comment headers of the packages it bundles,
GSAP's included. Lenis, rough.js, React and Next.js are MIT.

## Illustrations

`art/sources.json` lists every drawing the site uses, with its source address, artist and licence.

```
npm run art
```

downloads them and optimises them with SVGO. It recolours the ones that list colours to swap
(`scripts/recolor.mjs`); every colour named must be found, so a drawing that changed upstream is
refused instead of shown in the wrong colours. It refuses any file that holds more than drawing
(`scripts/svg-safety.mjs`: drawing elements and attributes only, plain colours, no scripts, links,
styles or comments). Then it writes `art/<set>/<name>.svg` and `art/CREDITS.md`. A drawing taken off
the list is deleted. The output is committed; CI never fetches anything. `lib/art.test.ts` checks the
committed files against the same rules, against the list, and against the credits.

Two were looked at and left out, so that nobody adds them back by accident: the Open Peeps crowd
strip (one of its figures holds a knife, another has a poo emoji on a laptop), and `standing-28`, who
repeats `standing-1` from the same closing crowd.

## Accounts and the signed-in app

The browser calls the API on the page's own origin: `next.config.mjs` forwards `/v1/*` to `API_URL`
(default `http://127.0.0.1:8080`), so the session cookies belong to the site and there is no CORS. In
production the edge routes `/v1` to the API itself. Calls go through `lib/api/client.ts`, typed from
`docs/openapi.json` (`npm run api:types` writes `lib/api/schema.d.ts` and `lib/api/limits.ts`;
`npm run api:check`, run in CI, fails when they are out of date). A call answered 401 renews the
session once and is tried again; tabs renew one at a time (a Web Lock), so one tab's renewal does
not spend the token another is using. Every failure comes back in one shape: status, code, message,
the fields at fault and, when rate limited, how long to wait.

- **Sign-in and sign-up** (`/login`, `/register`): email and password, or Google when the API offers
  it (`GET /v1/auth/providers`, asked on the server at most once a minute; when the API cannot be
  reached the button is left out rather than shown broken). The Google button is a plain link to
  `/v1/auth/google/start`. A new address comes back to `/register/google` to give a name, confirm
  the person is 18 or over and choose student or creator. A refused Google sign-in lands on
  `/login?error=<code>` and the page says why in words; a code it does not know shows nothing. A
  unit test checks the page's codes against the API's own list.
- **Where a person goes next**: `?next=` is followed only to a path on this site: never `//`, `\`,
  whitespace or a control character, the API or a sign-in page, and at most 512 bytes
  (`lib/next-path.ts`, the rules the API applies).
- **Emailed links** (`/verify-email/<token>`, `/reset-password/<token>`) are sent with
  `Referrer-Policy: no-referrer` and `Cache-Control: no-store`, share pages with `no-referrer` and
  `X-Robots-Tag: noindex, nofollow`. No account page is indexed.
- **The signed-in frame** (`app/(app)/layout.tsx`) sends a signed-out visitor to sign in and back
  afterwards, says so (with a retry) when the API cannot be reached, and shows each role only the
  places it can use: a creator Library, Studio, Live, Meetings, Courses and Team; an admin those and
  Admin; support Library, Meetings, Team and Admin; a student Library, Meetings and Team.
- **The library** (`/library`): recordings newest first, filtered by source, with the storage used
  against the quota. A recording can be renamed (a change made meanwhile somewhere else is loaded,
  not overwritten), deleted, have its comments turned on or off, and have its link copied (one is
  made if it has none; when the clipboard is refused, the address is shown to copy by hand).
- **A recording's page** (`/library/<id>`): its owner watches it (a signed-in viewing that reports
  where it is, so the next one resumes there, and stops with the server's reason when the recording
  goes; a mark naming the viewer moves from corner to corner), chooses who can watch and whether
  comments are on, makes links (each with an optional password and end; pressing again after a
  dropped answer gives back the same link), copies and revokes them, and reads and removes what
  people said. While the video is still on its way the page checks again by itself.
- **The bar stays on screen**, so the page keeps room above whatever is focused or scrolled to
  (WCAG 2.2, 2.4.11).

## Commands

```
npm run dev          # http://localhost:3000 (the API on :8080 for the account screens)
npm run typecheck
npm test             # unit tests (vitest)
npm run api:types    # write lib/api from ../docs/openapi.json
npm run api:check    # fail if lib/api is out of date
npm run build
npm run e2e          # browser tests; starts `next dev`, or reuses a server already on :3000
npm run art          # fetch the illustrations again (needs the network)
```

On Windows, start vitest from PowerShell or cmd. From Git Bash it stops with "Cannot read properties
of undefined (reading 'config')".

The browser tests run in parallel, on half the machine's cores by default. On a machine already busy
with other work, the first wave of pages can run past the 30 s limit (measured on 16 cores at about
65% load from other programs: 6, then 5, of the 20 tests timed out; with `--workers=4` all 20 passed
in 50 s). Fewer workers is the fix, not a longer limit:

```
npm run e2e -- --workers=4
```

## Tests

- **Unit** (`*.test.ts`, vitest):
  - The hand-drawn shapes are the same for the same seed and stay inside their bounds.
  - Every illustration is listed, credited, public domain and passes the safety check. The check
    itself refuses scripts, handlers, linked images, foreign objects, styles, referenced paints,
    unquoted attributes, a missing viewBox and comments.
  - Recolouring treats every spelling of a colour as one colour and leaves look-alike attributes
    alone. It reports colours it did not find and refuses a map that is not hex colours. Every swap
    the list asks for is in the committed files.
  - The recording clock's text.
  - The API client: one renewal on a 401 and one try again, a renewal another tab already made, the
    one failure shape, and the Google calls.
  - `next` paths, the headers each kind of page is sent with, the Google refusal codes against the
    API's list, the form checks, and the places each role sees.
  - The helpers kept from the first app: sizes in bytes, usage, teams, the library's rows, and the
    share page's thread and state.
- **Browser** (`e2e/landing.spec.ts`, Chromium; the landing page only so far — the account screens
  and the library get their suite against the real API with the rest of the app):
  - What the page says and links to (the hero's note on live streaming leads to its section), with
    no console errors or warnings and no failed requests.
  - Nothing is called planned, next, coming or not yet: every word a visitor can reach is checked,
    the closed answers and the drawings' descriptions included.
  - Every section, in order, and the places the menu points to.
  - The hero drawing, the live drawing and the editor are described in words, and every drawing
    loads, including those inside the SVG scenes.
  - The hero records (the clock runs), stops, copies the link and flies the plane.
  - With reduced motion, nothing animates, Lenis and the rail stay off, the headings are not split,
    and the end of every story shows: the stream out to every platform, the edit made (the cut moment
    gone, only the last caption word lit), the library's frames full.
  - With motion, once read to the end: every line is drawn, every part is shown, the cut moment is
    gone and the timeline closed up, every heading line is in place, the player reads 4:12, and
    nothing errs or warns.
  - The rail appears only on a wide, tall enough screen with motion. It comes and goes as the window
    changes, and slides the frames as the page scrolls.
  - The skip link is the first stop and leads past the header. Questions open and close from the
    keyboard.
  - No sideways scrolling and a three-line headline at 320, 390, 820, 1280 and 1920 pixels. Phones
    keep both ways in.
  - axe finds no WCAG 2.2 A or AA problem on a desktop or a phone, nor on a desktop with motion after
    reading to the end.
  - The response headers the edge checks for.

CI runs both, the browser tests against the production build.

## Serving it

`deploy/docker/web.Dockerfile` builds with `NEXT_OUTPUT=standalone`. Every page is sent with
`Content-Security-Policy: frame-ancestors 'none'`, `X-Frame-Options: DENY`,
`X-Content-Type-Options: nosniff` and `Referrer-Policy: strict-origin-when-cross-origin`
(`next.config.mjs`); `deploy/scripts/smoke.sh` checks the framing and content-type headers through
the edge. Every drawing and font is imported, so it is served from `/_next/static` with the build;
there is no `public/` folder.
