# Editing research: what 56 public repos teach us

We studied public repos to learn how good video editing and motion design are made, then build our own. Nothing here
is copied: the notes are in our words, and the cloned material lives outside this repository (`zeno-bench/`, not
committed). Where we later reuse code, it will be from a permissive license (MIT, Apache-2.0, BSD, ISC), through a
dependency or with the notice kept.

**How deep each repo was read.** *Read* means the skill or doc files that matter were opened. *Skimmed* means the
license, the structure, the dependency manifest and the README's opening were read, nothing more. Most of the 56 are
only skimmed so far; the ones that shape the design are read. Anything claimed below about a skimmed repo is what its
own README says, not something we ran.

## 1. What changes our design

These are the ideas worth taking, ordered by how much they change what we build.

1. **Stages talk through an edit list and a re-timed transcript** (herk-edit-kit, read). Every cutting stage writes an
   edit decision list plus the transcript with its times moved to the new timeline, so the next stage (motion
   graphics, captions, validation) never works against stale times. This is the contract between our stages.
2. **Cutting silence is deterministic, cutting mistakes is judged** (herk-edit-kit, read). Silence removal is a rule on
   word timestamps: a minimum pause to trim (about half a second), a little air kept before the first word and after
   the last. Mistakes are found mechanically as *candidates* (an immediate repeated word, a near-duplicate phrase
   found by word-set similarity, a short abandoned start that restarts) and then reviewed, because emphasis
   ("never, never") looks the same as a stutter to a machine.
3. **Captions have three roles** (HyperFrames, read). *Drop*: filler that is not shown. *Rail*: the default, verbatim
   lower-third subtitle. *Embed*: a rare, earned headline word placed behind the speaker. The caption is an overlay on
   the whole frame, never a reserved band that makes the picture shift. Embedding every word is the common mistake.
4. **Scenes are joined by one motion law** (HyperFrames, read). How a scene leaves decides how the next one enters:
   same axis, same direction, matched speed, cut mid-motion. Plus a render rule that bites in practice: paint an opaque
   stage behind scene wrappers, or a cross-fade dips to the renderer's white page and flashes at every seam.
5. **A separate judge raises quality** (mg-styles-15, read). A second model that did not make the film scores it on
   seven dimensions (style fidelity, concept, motion craft, typography, finish, sound sync, technical), with anchors
   that stop inflation (5 = student, 7 = solid professional, most first renders deserve 5 to 7), and returns fixes
   with timecodes and numbers. The maker then revises. Spec checks are mechanical: exact duration, about -14 LUFS,
   true peak at or below -1 dBTP, no unintended black or static spans, hits aligned with audio onsets.
6. **Ask which kind of job it is before doing it** (video-shotcraft, read in part). Three modes: use a finished
   template, let the agent decide everything, or co-create with confirmations at brief, direction, shot mapping and
   storyboard. The agent inspects first, recommends one, and waits. It never silently picks. This is our answer to a
   vague prompt: understand the footage, offer a plan, confirm, then spend render time.
7. **The first three seconds decide** (herk-edit-kit, read). The first editorial gate is "is someone convinced to watch
   to the end?", before polish. A reference video is studied with contact sheets and frame strips around transitions,
   its mechanisms are borrowed and its branded content is not, and the analysis states what could not be judged (for
   example sound, if no audio was heard).
8. **Frames are measured, not eyeballed** (HyperFrames reverse skill, read). Cuts are detected from the pixels (including
   jump cuts and punch-ins that scene-score tools miss), canvas size and frame rate come from the original (NTSC
   rates stay fractions), and output is diffed against the original at chosen times.
9. **FilmCraft is a real editor engine in Rust** (storytold, structure and README read). 33 crates including edit,
   engine, render, export, codecs, color, scopes, captions, speech and audio-dsp; native and in the browser through
   WebAssembly; MIT OR Apache-2.0; its own README says "young and moving fast". It is the first candidate for our
   timeline and render core, pending a benchmark on long footage.

## 2. What we will build from this

Order of work, each step measurable:

1. Transcribe with word times (WhisperX; benchmark against a narration with known word starts: in progress).
2. Edit list and re-timed transcript as the shared format.
3. Deterministic silence cut, then mistake candidates with a review step.
4. Captions with the drop / rail / embed model.
5. Overlays rendered through HyperFrames (Apache-2.0), not Remotion (see licenses).
6. A judge loop with the rubric above, on a fixed set of real clips, before any claim of quality.
7. Spike FilmCraft's edit, captions and speech crates against our Rust worker.
8. An intent layer in front of all of it: footage understanding first, then the user's words, then a plan to confirm.

## 3. Licenses that matter

| Repo | License | What it means for us |
| --- | --- | --- |
| HyperFrames | Apache-2.0 | Use as the overlay and caption renderer. Keep the notice. |
| FilmCraft, EffectCraft | MIT OR Apache-2.0 / Apache-2.0 | May be used and adapted. |
| WhisperX | BSD-2-Clause | Use. |
| librosa | ISC | Use. |
| rembg, Excalidraw, three.js, Motion, anime.js, Lottie, Manim | MIT | Use. |
| Real-ESRGAN | BSD-3-Clause | Use (the repo has not been updated since 2024). |
| video-shotcraft | Apache-2.0 | Its shot recipe cards may be adapted with the notice kept. |
| mg-styles-15, oil-motion, papercraft, gsap-skills, hallmark | MIT | Adapt with the notice. |
| Impeccable, Open Design, anidoodle, motionmaxxing | Apache-2.0 | Adapt with the notice. |
| herk-edit-kit | MIT | Its logic is simple enough to reimplement; keep a credit. |
| **Remotion** | custom | Free only for individuals, non-profits and companies up to 3 people; larger for-profit use needs a paid license, and building a derivative to sell is forbidden. **Not our renderer** unless we buy a license. |
| **OpenMontage** | AGPL-3.0 | Study only. Linking or copying would oblige us to publish our service's source. |
| ComfyUI, OBS Studio, LosslessCut, mcp-for-blender | GPL | Separate process only, or study only. |
| FFmpeg | LGPL/GPL (depends on build) | Run as a separate process. The local build is `--enable-gpl`; a shipped one must be chosen deliberately. |
| GSAP | custom ("free", terms to read) | Read its terms before shipping it inside an editor product. |
| anthropics/skills, remotion skills | not declared | Study only. |

## 4. The 56 repos

Use: **run** (as a tool or dependency), **adapt** (take ideas and, with notice, small parts), **study** (ideas only), **skip** (not for this product).

| Repo | Read | Use | The catch |
| --- | --- | --- | --- |
| heygen-com/hyperframes | read | run | HTML, CSS and JS become deterministic MP4; skills for captions, motion law, seams, remaking a video; registry of blocks. |
| nateherkai/herk-edit-kit | read | adapt | The whole talking-head pipeline as skills: cut silences, cut mistakes, beats, short-form edit, style library. |
| Vincentwei1021/video-shotcraft | read in part | adapt | 124 shot recipe cards with demo source, a template film, six-stage workflow, sound-effect sourcing, three job modes. |
| Vincentwei1021/mg-styles-15 | read | adapt | 15 styles with prompts and source; the judge rubric and the make, judge, fix loop. |
| storytold/filmcraft | read in part | run (spike) | Pure-Rust non-linear editor, 33 crates, WebAssembly build. |
| storytold/effectcraft | skimmed | study | Motion graphics and effects studio in Rust. |
| storytold/anicraft, soundcraft, photocraft | skimmed | study | 2D animation, audio workstation and image editor in Rust; ideas for later. |
| storytold/craft-libs, artcraft, autocraft | skimmed | study | Shared Rust libraries, an AI image and video IDE, and a repo-maintenance harness. |
| m-bain/whisperX | skimmed | run | Word-level timestamps for transcription. |
| librosa/librosa | skimmed | run | Beat and onset analysis for syncing cuts to music. |
| danielgatis/rembg | skimmed | run | Background removal, for subject cutouts. |
| Real-ESRGAN | skimmed | optional | Upscaling. |
| QwenAudio/CosyVoice | skimmed | optional | Text to speech with zero-shot voices. |
| FFmpeg/FFmpeg | skimmed | run | Cutting, rendering, loudness; stays a separate process. |
| remotion-dev/remotion, remotion-dev/skills | skimmed | study | React-based video; license blocks our use. Its skills show good practice for composition code. |
| OpenMontageInc/OpenMontage | skimmed | study | 141 skills and pipelines for agentic video; AGPL, ideas only. |
| juliangarnier/anime, motiondivision/motion, greensock/gsap, gsap-skills | skimmed | adapt | Web animation engines and the skill notes on using them well. |
| airbnb/lottie-web | skimmed | adapt | Plays After Effects animation exported as JSON. |
| ManimCommunity/manim | skimmed | optional | Precise math and technical explainer animation. |
| Tejashmakwana/motionmaxxing | skimmed | study | A rating and measurement approach to keyframe quality. |
| Vincentwei1021/anything2explainer | skimmed | study | Topic to narrated explainer with chapter bar; license unclear. |
| oil-oil/oil-motion | skimmed | study | Motion tied to scroll and touch on web pages; not for video. |
| Excalidraw | skimmed | adapt | Hand-drawn diagram look, a good style for narration diagrams. |
| three.js, three-gpu-pathtracer, postprocessing, three.quarks, tweakpane | skimmed | later | The 3D path: scene, lighting, bloom and particles, and a panel for tuning parameters. |
| JoltPhysics, Unity MCP, mcp-for-blender, blender-skills, 3dviz-pro-max, anatomy, dream-loop | skimmed | skip or later | 3D, physics and game tooling; not needed for shorts and explainers. |
| ComfyUI | skimmed | optional | Image and video generation graph; GPL, separate process only. |
| OBS Studio, LosslessCut | skimmed | study | Capture and lossless cutting; GPL. |
| Impeccable, Open Design, hallmark, unslop, papercraft, anidoodle | skimmed | adapt | Design taste rules and ways to avoid generic AI look. |
| anthropics/skills | skimmed | study | The skill format itself. |
| universal-modder, awesome-gamedev-agent-skills, pixelfx, sprite-gen, threejs-game-skills | skimmed | skip | Game and sprite work; not our product. |

## 5. What we do not yet know

- Whether FilmCraft's crates compile into our workspace, run in the browser at useful speed, or handle an hour of footage.
- How well WhisperX times words on our hardware (RTX 4050, 6 GB): benchmark running.
- Whether a cheaper model can fill the shot recipes well, or only a stronger one can.
- How far the judge's scores agree with a human's. That needs a small set of clips we rate ourselves.

## 6. The competitor to beat: OrionEdits

Read from its public pages on 1 Dec 2026 (home, docs, Layercut, clone-a-creator, colour grading). **Everything here is what
Orion says about itself.** We have not bought or run it, and have not judged its output quality.

**What it is.** A Claude MCP plus a local app (Mac and Windows, about 320 MB), used from Claude Code, Claude Desktop,
Codex, OpenCode or Antigravity. You give your AI app a raw clip and one command; it returns a finished short.
It runs on the user's own AI subscription (no credits sold), footage stays on the computer, and the price is $99 once
(launch price; $29 monthly, $99 yearly).

**What it claims to do.**

- Five layers per short: cut (dead air, fillers, retakes, best take kept), typography (word-by-word captions in 30
  styles, a giant word *behind the speaker*), motion graphics (plates, charts, scenes landing on the word they belong
  to), sound (an effect on every pop-in, music ducked under the voice) and camera (zoom-outs, punch-ins, shakes).
- Nine "skills", each a whole reel recipe: Billboard, Layercut, Spiral, Vox Collage (a film from a script, no camera),
  Eclipse, Explainer, Wine, Aurora, Retro. A published library of 235 prompts to remix.
- "Clone a creator": it studies five public reels of someone, measures pace (for example about 23 cuts a minute),
  caption look, colour and motion, and applies that to the user's own footage.
- A colour skill that grades every shot and keeps one look across the whole video.
- Token-lean by design: the AI reads the transcript and a few stills, while the heavy video work runs locally.
- It checks its own rendered frames before saying done, every change is one undo step, and the timeline is also a
  text file that can be printed, changed and applied again (validated before it applies).
- Asks before it guesses.

**Where it is thin** (from its own pages, not from testing):

| Gap | What we can do instead |
| --- | --- |
| Shorts of 15 to 30 seconds are the showcase; long-form is not shown. | Long-form is in scope for us, but only after the long-footage benchmark. |
| Needs a desktop install and the user's own Claude/Codex plan. | Browser-first; footage local by default; the AI part switchable. |
| Ends at an exported file. No review, no sharing, no team. | Zeno already has share links with comments on the exact moment, workspaces, courses and payouts. The edit and its review live in one place. |
| Nine fixed recipes. | A recipe library of 100+ shot recipes (see video-shotcraft), each tested. |
| "Clone a creator" studies other people's reels. | We take **references the user supplies** and keep a style recipe (pace, caption look, colour), never the footage, and say what could not be judged. |
| No published quality numbers. | We publish judge scores, a blind human comparison, time and cost for the same clips. |

**What we must match, not skip:** a word placed behind the speaker (needs a person matte: rembg or a face/body
segmenter, kept off the face), captions timed to words in many styles, sound effects and music ducking, one grade
across shots, an undo step per change, and a timeline that is also text.

**What we cannot beat on:** price. $99 once is hard to undercut. We win on the whole workflow and on measured quality,
or not at all.

**How we will know.** The rubric from mg-styles-15, run on the same raw clips: ours, and Orion's *public* before-and-after
showcase clips as the baseline to score against (viewing only). A blind human comparison decides, not our own judge.
We do not say "better" until that is done.

## 7. The research loop

Ingest is a loop, not a step. One pass is: **ingest** a source, **extract** its catches in our words, **map** each catch
onto the capability matrix below, **measure** what is still unproven, **pick** the next sources from the gaps. The raw
material stays in `zeno-bench/`; only notes in our words and our own code come into this repository.

**Capability matrix** (each row needs three things before we call it done: two independent sources agreeing or one
primary source read in full; the algorithm written down with its numbers; a prototype that passes its metric).

| Capability | Sources so far | Algorithm written | Prototype and metric |
| --- | --- | --- | --- |
| Word-level transcript | WhisperX (skimmed) | no | benchmark running: word start error against known times |
| Silence and filler cut | herk-edit-kit (read), Orion (claim) | partly (section 1) | no |
| Retakes and stutters | herk-edit-kit (read) | partly | no |
| Captions: roles and styles | HyperFrames (read), Orion (claim) | partly | no |
| Word behind the speaker | Orion (claim), HyperFrames embed (read) | no | no (needs a person matte) |
| Motion graphics landing on words | HyperFrames, video-shotcraft (read in part), Orion (claim) | no | no |
| Camera zooms and shakes | Orion (claim), shotcraft | no | no |
| Sound effects and music ducking | video-shotcraft sound notes (not read), Orion (claim) | no | no |
| One grade across shots | Orion (claim) | no | no |
| Style from a reference | herk reference analysis (read), Orion (claim) | partly | no |
| Judge and revise loop | mg-styles rubric (read) | yes (section 1) | no |
| Intent layer for vague prompts | shotcraft modes (read in part) | partly | no |
| Timeline as text, undo steps | Orion (claim), Codex's Studio project file | no | partial (Studio has undo and a JSON project) |
| Render engine | HyperFrames (read), FilmCraft (read in part) | no | not benchmarked |

**Stop rule.** The loop ends for a row when its three boxes are filled. It ends overall when every row is done, or
after three passes in a row that add no new catch. A pass that finds a new catch reopens the row it touches. Rows with
no prototype after the sources are read are the next work, not more reading.

### What Orion's public demo clips show

Two before-and-after pairs from its site (Layercut and Billboard) were measured and their frames looked at, for study
only; they are kept outside this repository and nothing from them is reused. These are *our observations of two
marketing clips*, not a verdict on the product.

| | Layercut (after) | Billboard (after) |
| --- | --- | --- |
| Format | 720x1280, 30 fps, 22.9 s (raw clip 23.1 s) | 540x960, 30 fps, 12.0 s (raw clip 15.0 s: 3 s of dead air gone) |
| Loudness | -14.0 LUFS, sample peak -1.5 dBFS | -13.8 LUFS, sample peak **+0.1 dBFS** (at the clip ceiling; true peak not measured) |
| Hard cuts by scene score | 1 (it is one take plus graphics) | 0 |

What the frames show in Layercut: a very large condensed chrome word **behind the speaker's head**, partly hidden by
it, keyed to the spoken keyword; small caption lines on the lower third with one serif-italic accent word; glass pill
"notifications" beside the head; thin dials, radar sweeps and dotted globes behind the head; and now and then a whole
**scene between lines** (dark corrugated backdrop, a diagonal light sweep, a headline and a small diagram of person
icons or pills) while the voice continues. One warm, saturated grade across it. Billboard: one big glowing word per
phrase over a small lead-in word, and whip-style motion-blur moves between phrases.

What this tells us to build, and where there is room to be better:

- The look comes from a **person matte that stays stable on hands and hair**, a fixed type system (condensed display
  face, serif italic accent, small caps rail) and a small set of repeating scene types, not from freeform generation.
  That is a recipe library plus an engine, with the model choosing and filling in.
- Loudness is a measurable target: about -14 LUFS with true peak at or below -1 dBTP. One of the two samples sits at
  the ceiling, so staying under it is cheap to do better.
- A matte that flickers would be visible at once. Matte stability is the first thing to test.

## 8. Measurements so far

**WhisperX, "small" model, English, on a 50.8 s narration with 121 words** (Windows text-to-speech, so the words are
known; the speech is synthetic and clean, which flatters the result). It ran on the **CPU** by mistake (the install
replaced the CUDA build of PyTorch), so its speed numbers do not describe the GPU case: 11 s to transcribe, 106 s to
align, on the CPU.

- Word error rate **4.1%** (5 of 121 words wrong). The notable miss is a technical term: "Redis" came out as "readies".
  Domain words need a glossary or a prompt.
- Word start times against the text-to-speech engine's own word events: the engine's clock was scaled wrongly (its last
  word is at 68 s in a 50.8 s file), so absolute errors cannot be read. After a straight-line fit between the two
  clocks, the 117 matched words agree to a **median of 15 ms, 90th percentile 34 ms, maximum 67 ms**. This shows the
  two clocks agree; it is not an independent ground truth, and real speech will be harder.
- Not yet measured: GPU speed, real speakers, a longer recording, a noisy room, a medium or large model.

## 9. Orion's nine styles, taken apart

From screenshots of its style picker (one frame per style), plus the two clips measured above. These are our
observations of marketing frames. They show the *look*; they say nothing about timing or smoothness, which a still
cannot show. The people in the frames are not named here and no footage is kept or reused.

| Style | What a frame shows | Primitives it needs |
| --- | --- | --- |
| Billboard | One huge lime sans word at the top, a small lead-in line above it; tighter crop than the raw clip; whip-style motion blur between phrases. | word layer (behind or over), lead-in line, punch-in, blur transition |
| Layercut | Chrome condensed word behind the head; a dotted globe and ring around the head; serif-italic accent caption over a small-caps lead-in; a notification pill at the bottom. | person matte, word behind, orbit ring and dots, caption system, pill |
| Spiral | Dark scene; a translucent green ribbon spiralling around the speaker; a cream UI card (checklist) and icon bubbles on dotted paths; a ghosted blurred word behind; a caption pill. | matte, 3D ribbon, UI cards, path-following bubbles, ghost word |
| Vox Collage | No camera. Paper-collage cut-outs of landmarks with white sticker outlines, a huge serif word, torn paper strips as captions, a height scale; beige paper texture. | cut-out assets, sticker outline, paper texture, scale and labels (this one needs images, not footage) |
| Eclipse | Pure black background, a huge glowing neon-blue word across the top, the face lit, a caption pill. | background removal to black, neon glow text, rim light |
| Wine | Wine-red radial backdrop replacing the room, a big white bold name word with a small icon, the subject cropped low, bold captions with the current word highlighted. | matte, background replace, name tag, karaoke captions |
| Aurora | Dark blurred room; a gold glow around the subject's outline; a gold serif-italic lead-in with a white bold phrase at the top. | matte, background blur and darken, rim glow from the matte edge, serif-italic headline |
| Explainer | Cream paper board; the video as a tilted photo card with a shadow on one side; bold text at the left. | scene layout, card with shadow, headline text; no matte needed |
| Retro | Red and cream concentric-ring backdrop, a distressed condensed headline, a small caption, grain. | matte, vector pattern backdrop, distressed type, grain |

**The point:** nine looks, about a dozen primitives. Build the primitives once and well; a style is a recipe over them.

| Primitive | Needed by | State |
| --- | --- | --- |
| Person matte, stable over time | Layercut, Spiral, Eclipse, Wine, Aurora, Retro | tested (section 10), not good enough yet |
| Word layer behind the subject | Layercut, Billboard, Spiral | prototype works on a still-camera clip |
| Background replace, blur, darken | Eclipse, Wine, Aurora, Retro | not built |
| Rim glow from the matte edge | Aurora, Eclipse | not built |
| Caption system (rail, karaoke, accent word) | all | not built |
| Neon, chrome, distressed type | Eclipse, Layercut, Retro | not built |
| Cards, pills, bubbles on paths | Layercut, Spiral, Explainer | not built |
| 3D ribbon and orb | Spiral, Wine (orb, from its description) | not built |
| Punch-in and whip blur | Billboard and all | not built |
| Paper and grain textures, vector backdrops | Vox Collage, Retro, Explainer | not built |
| Cut-out assets from images | Vox Collage | not built (needs matte on stills and images) |
| Sound: effects, music, loudness | all | not built |

## 10. What "smoother and better" means, as numbers

A still cannot show smoothness, so we define it in terms we can check on our own renders and on any clip we compare
against. A render passes only if all of these hold.

1. **Constant frame rate, no repeated or dropped frames.** 30 fps at least; 60 fps where the source allows.
2. **Every move is eased.** No linear motion. Entrances and exits use curves; movements overlap a little; nothing stops
   dead. Fast moves get motion blur (a shutter of about half a frame time, sampled over several sub-frames).
3. **Matte stability.** Frame-to-frame overlap of the matte stays high and its edge does not shimmer; the edge is
   smoothed over time but not so much that it lags a moving hand. Measured: mean overlap, minimum overlap, edge jitter.
4. **Supersampled rendering.** Render large and scale down, so type and edges are not stair-stepped; dither gradients
   so there is no banding.
5. **Sound.** About -14 LUFS, true peak at or below -1 dBTP, audio and picture within 40 ms, music ducked under speech.
6. **Bitrate.** The public demo clips we measured are web previews at 0.7 to 0.9 Mbps; a finished export should be
   clearly cleaner at the same size.
7. **The first frame matters.** The hook is visible in the first three seconds (see the research notes above).

Each recipe gets a short fixed test: render a known clip, check 1 to 5 by script, have the judge score the rest, and
keep the numbers next to the recipe.

## 11. Matte tests so far (private test on one sample clip, still camera)

| Model | Device | Speed at 540x960 | Frame-to-frame overlap |
| --- | --- | --- | --- |
| u2net_human_seg (via rembg) | CPU | 1.9 fps | mean 0.997, min 0.989 |
| u2net_human_seg (via rembg) | RTX 4050 GPU | **7.0 fps** (144 ms a frame) | mean 0.997, min 0.989 |
| BiRefNet portrait (via rembg, ONNX) | RTX 4050 GPU | **0.1 fps** (17.7 s a frame) | mean 0.997, min 0.988 |
| MediaPipe selfie segmenter | CPU only | **82.8 fps** (12 ms a frame) | mean 0.998, min 0.994 |
| MediaPipe selfie multiclass | CPU only | 7.1 fps (140 ms a frame) | mean 0.993, min 0.975 |

Looked at by eye on frames: the head and shoulders are found and a word placed behind the head is hidden by it, as in
Orion's Layercut. The silhouette is **coarse**: the torso is one smooth blob and the hair edge has no strands. That
is enough for a big word that only the head crosses, and not enough for glow or sharp cut-outs on hair. The GPU is
only 3.7 times faster than the CPU because the work around the model (resizing, copying) runs on the CPU. At this
speed a 30 s clip at 30 fps takes about two minutes; an hour of footage would be far too slow, so long-form needs the
matte only where a style uses it.

**What the later rows say.** BiRefNet was far too slow through ONNX on this 6 GB card (the 928 MB model probably does not
fit comfortably; not investigated) and looked no better than u2net on this clip. **MediaPipe's selfie segmenter is about
12 times faster than u2net on the CPU alone and slightly steadier frame to frame**, and it is built to run in a browser.
By eye its silhouette is as good as u2net's around the head, with a few soft grey patches low in the torso. That is
fine for a word behind the head and not yet for hands, glow or sharp cut-outs. Cautions: one clip, one camera, good
light, one person; the speed is this laptop's CPU, not a user's. The mask edge smoothness and hand cases are untested.
Decision for now: use MediaPipe's fast segmenter for the word-behind-head primitive and the on-device path, keep a finer
model for cut-outs where speed matters less, and test both on more footage before choosing.
