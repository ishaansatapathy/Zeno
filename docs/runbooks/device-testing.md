# Device testing

> The web app was removed on 22 December 2026 to be rebuilt from scratch. The `web/` files named here
> are those of the first version (in git history, last in `d5944c5`); the checks still apply to the
> share page and player when they come back.

What has been checked on phones and browsers, what has not, and how to do the rest. **No real device has been tested
yet**: every cell in the device table below says so. What exists is an emulated measurement on a desktop browser and a
reading of the player code against the known risks. Neither is a substitute for a handset; both say where to look first.

## Emulated measurement (a desktop Chromium pretending to be a phone)

`web/scripts/emulated-device.mjs` opens the public pages with a 412 x 915 touch screen at 2.625x, an Android Chrome
user agent, Chrome's own "Slow 4G" and "Fast 3G" network presets, a CPU slowed four times, and a cold cache each time.
It reports the median of five runs. Production build, API and web on the same machine, so there is no real network
between the page and its server (the throttle is the only one).

```sh
cd web && npm run build && npm run start      # with the API and its dependencies running
node scripts/emulated-device.mjs --profile slow-4g      # or fast-3g, or none
```

Measured on 16 Dec 2026, Ryzen 7 7435HS laptop, Chromium from Playwright (times in ms, sizes are bytes on the wire):

| Page | Network | First paint | Largest paint | Loaded | Script | Total |
|---|---|---|---|---|---|---|
| `/` | none | 440 | 440 | 1 016 | 206 KB | 335 KB |
| `/` | Slow 4G | 1 748 | 1 748 | 2 404 | 206 KB | 335 KB |
| `/` | Fast 3G | 3 300 | 3 300 | 4 462 | 206 KB | 330 KB |
| `/login` | none | 164 | 164 | 448 | 220 KB | 350 KB |
| `/login` | Slow 4G | 1 000 | 1 000 | 1 952 | 220 KB | 350 KB |
| `/login` | Fast 3G | 1 944 | 1 944 | 3 387 | 220 KB | 350 KB |
| `/register` | none | 172 | 172 | 503 | 218 KB | 341 KB |
| `/register` | Slow 4G | 1 172 | 1 172 | 2 040 | 218 KB | 341 KB |
| `/register` | Fast 3G | 2 072 | 2 072 | 3 364 | 218 KB | 341 KB |

What to take from it, and what not to:

- The size is the stable number (the same on every run); the times moved by about a third between batches (the home
  page's first paint on Fast 3G was 2.5 s in one batch and 3.3 s in the next), so read them as "a few seconds", not as a
  figure to quote.
- A sign-in page that ships about 220 KB of script is the thing to look at. On a 1.6 Mbit/s link that is over a second
  of transfer before the page can react, and on a phone slower than this laptop the parse time comes on top. No change
  was made today: nothing here says which part of the 220 KB the page needs.
- The player (hls.js) is not in these pages: it is loaded only when someone presses play (`web/lib/hls.ts`).
- It is not a phone. The CPU is the host's, slowed by a multiplier; there is no real GPU, memory pressure, heat, WebView
  or Safari (this machine has Chromium only). **Start time of a video on slow 4G**, the named metric of this stage, is
  not measured: it needs a real encrypted video and a real handset.
- The public course catalogue has no page in the web app yet (only the API), so there is nothing to measure for it.
  `/courses` is the signed-in dashboard and is not included.

## What the code says about the known risks (read, not run)

| Risk | What the code does | Verdict |
|---|---|---|
| Safari's tracking prevention and cookies across subdomains | The web app and the API are one hostname (`/v1/*` is routed to the API by Caddy, `deploy/caddy/Caddyfile`), and cookies are `SameSite=Lax`. The key server is on its own hostname but reads no cookie at all (it answers to the playback token in the URL). | Not at risk by design; confirm on an iPhone anyway. |
| The watermark in fullscreen | The watermark is an element laid over the `<video>` (`web/components/share/Player.tsx`), and the video uses the browser's own controls, so the fullscreen button the browser draws puts **the video element** into fullscreen, not the box that holds the watermark. The element on top is then not shown. On iPhone, fullscreen is always the system player, which never shows page elements. The design notes (Day 20/21) call for fullscreen of the container, and nothing in the code does that. | **Likely hole, not yet confirmed on a device.** First thing to check. |
| Autoplay | `play()` is called when the playlist loads and its refusal is swallowed (`web/lib/hls.ts`); the viewer then presses play. The player starts after a click on the cover anyway. | Fine in design; check on iOS and the in-app browsers. |
| hls.js memory on a low-RAM phone | The forward buffer is capped (30 s, 60 s at most) but the buffer kept behind the playhead is not set, so hls.js keeps its default. | Candidate: measure the memory of a one-hour lesson on the 2 to 3 GB phone before changing it. |
| iPhone before iOS 17.1 | No Media Source Extensions, so the page falls back to the browser's own HLS (`web/lib/hls.ts`); the message for a browser with neither is written. | Test on an old iPhone: that path has no automated coverage in a real browser. |
| In-app browsers (Instagram, WhatsApp) | The only response header on pages is `frame-ancestors 'none'` plus two small ones (`web/next.config.mjs`), so a restrictive WebView will not be blocked by the page's own policy. Nothing else is known. | Test sign-up and payment inside them. |
| Pointer events, orientation, call interruptions, battery | Not read. | Test on a device. |

## Getting a phone to the stack

Cookies are `Secure` outside development, and several mobile features need HTTPS, so a phone on the LAN over plain HTTP
tests less than it appears to. Use the trial production stack that `deploy/scripts/smoke.sh` brings up
(`deploy/compose.prod.yml` with its trial overrides) behind a tunnel that gives it a real HTTPS address, and set the web
app's public URL and `COOKIE_SECURE` to match. Write down the address, the build (`git rev-parse HEAD`) and the date
next to the results.

## The matrix

Fill one row per device, one cell per check: `pass`, `fail: what happened`, or `not run`. A failure gets an issue and a
line in the fix list; start time on slow 4G is a number, in seconds, from pressing play to the first moving frame.

Devices to cover: a low-end Android (2 to 3 GB of RAM) on a throttled 4G connection in Chrome and in the Instagram and
WhatsApp in-app browsers; a mid-range Android; an iPhone on a recent iOS and one on an older iOS; desktop Chrome,
Firefox, Safari and Edge; a tablet.

Checks per device: sign-up; paying (test mode); start time on slow 4G; adaptive step-up; low-bandwidth and audio-only
(not built yet: the player has no such mode); watermark visible and moving, **including in fullscreen**; fullscreen and
rotation; resume; the screen-limit dialog; background and foreground; a call interrupting; battery and heat over a
one-hour lesson; uploading from the phone; joining a live class (the live service is still a stub).

| Device | Browser | Sign-up | Pay | Start time (slow 4G) | Step-up | Watermark in fullscreen | Resume | Background | One hour |
|---|---|---|---|---|---|---|---|---|---|
| Low-end Android | Chrome | not run | not run | not run | not run | not run | not run | not run | not run |
| Low-end Android | Instagram in-app | not run | not run | not run | not run | not run | not run | not run | not run |
| Low-end Android | WhatsApp in-app | not run | not run | not run | not run | not run | not run | not run | not run |
| Mid-range Android | Chrome | not run | not run | not run | not run | not run | not run | not run | not run |
| iPhone, recent iOS | Safari | not run | not run | not run | not run | not run | not run | not run | not run |
| iPhone, older iOS | Safari | not run | not run | not run | not run | not run | not run | not run | not run |
| Tablet | Chrome or Safari | not run | not run | not run | not run | not run | not run | not run | not run |
| Desktop | Chrome | not run | not run | not run | not run | not run | not run | not run | not run |
| Desktop | Firefox | not run | not run | not run | not run | not run | not run | not run | not run |
| Desktop | Safari | not run | not run | not run | not run | not run | not run | not run | not run |
| Desktop | Edge | not run | not run | not run | not run | not run | not run | not run | not run |

The fullscreen column is worth doing first, on any device: if the watermark disappears there, the fix is a design
change (fullscreen of the container with our own button, which iPhone does not allow for anything but the video itself),
so it should be known before the rest.
