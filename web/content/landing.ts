/**
 * Every word on the landing page. It describes Zeno as the plan has it once every month of it is
 * done (docs/DAILY_PLAN.md, "PLAN v2"; docs/studio-design.md): the extension and the studio, live
 * streaming, the editor and meetings, all as features that exist. So the page must not go live
 * before they are built (docs/web.md). The numbers are the exception: each one in `measured`, and
 * in the steps of `how`, is measured today, and its source is named. Nothing is tied to one country
 * or one currency.
 */

export const links = {
  start: "/register",
  signIn: "/login",
} as const;

export const nav = [
  { label: "How it works", href: "#how" },
  { label: "Live streaming", href: "#live" },
  { label: "Editing", href: "#edit" },
  { label: "Questions", href: "#faq" },
] as const;

export const header = {
  home: "Zeno home",
  signIn: "Sign in",
  start: "Get started",
} as const;

export const hero = {
  /** Set as three lines on every screen; each must fit its column (Hero.module.css sizes for it). */
  title: ["Record it once.", "The link is ready", "when you stop."],
  lead: "Zeno records your screen, camera and voice, in your browser or in the Zeno studio for Windows and Mac, and uploads while you talk. Anyone with the link can watch, without an account, on whatever connection they have.",
  primary: "Get started",
  secondary: "See how it works",
  scene: {
    /** What the drawing shows, for anyone who cannot see it. */
    description:
      "A drawing of a lesson being recorded: a browser window with a fraction on the board and the teacher's camera in a bubble. Pieces of the recording float up to the cloud while she talks. When she stops, the link is copied, and a paper plane carries it to three people watching at 720p, 360p and 144p.",
    tab: "Fractions, lesson 4",
    board: "¾ = 0.75",
    rec: "REC",
    copied: "Link copied",
    code: "/s/Vq3k9TzLx2",
    cloud: "uploaded as you talk",
    viewers: "anyone with the link",
    qualities: ["720p", "360p", "144p"],
  },
  /** Live streaming, in the first screen too, under the buttons. Links down to its section. */
  live: {
    title: "Live streaming",
    text: "Go live on YouTube, Twitch and Instagram at once from the Zeno studio, then cut the stream into clips.",
    pill: "LIVE",
  },
} as const;

/** The chores that come after recording, which Zeno does during it (docs/extension.md). */
export const chores = {
  before: "Recording is the easy part. Then come the chores:",
  items: ["export the file,", "upload it,", "wait for the bar,", "copy the link."],
  note: "Zeno takes care of all four: it uploads while you talk, and when you stop, the link is already on your clipboard.",
} as const;

export const how = {
  id: "how",
  title: "How it works",
  lead: "From the first click to somebody watching, in four frames.",
  steps: [
    {
      title: "Pick what to share",
      text: "A tab, a window or the whole screen, with your camera and microphone if you want them. Zeno remembers what you chose last time.",
      options: ["Screen", "Camera", "Microphone"],
      button: "Start recording",
    },
    {
      title: "Talk",
      text: "Every second is written to disk and sent up while you speak. If the browser crashes, you lose one second at most.",
      note: "even if this happens",
    },
    {
      title: "Stop",
      text: "The link was made the moment you started. When you stop, it is on your clipboard: 176 to 184 milliseconds in our end-to-end test.",
      copied: "Link copied",
      time: "0.18 s",
    },
    {
      title: "They watch",
      text: "No account needed. Every video is made in five sizes, 144p to 720p, plus audio only, so a slow connection still plays.",
      qualities: ["720p", "360p", "144p", "audio"],
    },
  ],
} as const;

/**
 * Live streaming from the studio (plan v2, M3; docs/studio-design.md). Streams go from the
 * streamer's computer straight to each place ticked for that stream, one encode per shape (wide,
 * tall), and Zeno can host the stream itself (crates/live). The chat merges YouTube and Twitch only:
 * the plan promises no other platform's chat.
 */
export const live = {
  id: "live",
  title: "Go live everywhere at once",
  lead: "The Zeno studio streams to the places you tick: YouTube, Twitch, Instagram, anywhere that gives you a stream key, or a Zeno link that anyone can open. Wide for screens and tall for phones at the same time, straight from your computer.",
  /** What the drawing shows, for anyone who cannot see it. */
  description:
    "A drawing of the Zeno studio, live: the teacher on camera beside her slides, and one chat with comments from YouTube and Twitch. Her stream goes to the three platforms ticked for it: YouTube and Twitch get it wide, Instagram gets it tall.",
  studio: {
    title: "Zeno studio",
    live: "LIVE",
    button: "Go live",
    chat: "chat",
  },
  /** In the order drawn. `tone` marks a platform's comments in the chat; `shape` is what it is sent. */
  destinations: [
    { name: "YouTube", shape: "wide", tone: "blush" },
    { name: "Twitch", shape: "wide", tone: "lilac" },
    { name: "Instagram", shape: "tall", tone: "butter" },
  ],
  points: [
    { title: "Only where you tick", text: "Pick where each stream goes. Only those places get it, sent straight from your computer to each." },
    { title: "Wide and tall at once", text: "A wide stream for screens and a tall one for phones, from the same scene." },
    { title: "One chat", text: "Comments from YouTube and Twitch in one place, and you answer from there." },
    { title: "Kept in your library", text: "Every stream is recorded into your library, ready to share as a link when it ends." },
  ],
} as const;

/**
 * The editor (plan v2, M4, and the editor quality bar, v2.7): the transcript cuts the video,
 * captions come word by word, a tall cut follows the face, and screen recordings zoom where the
 * clicks were. Captions and reframing run on the user's computer (docs/studio-design.md).
 */
export const edit = {
  id: "edit",
  title: "Edit by deleting words",
  lead: "Zeno writes out everything you said. Delete a word, or every “um”, and the video loses it too. Then add captions, and a tall cut for Shorts and Reels that keeps your face in the frame.",
  /** What the drawing shows, for anyone who cannot see it. */
  description:
    "A drawing of the Zeno editor. The teacher's video plays with a caption under it, the word she is saying lit up. Below the video is what she said, written out, with “um” struck through, and on the timeline that moment is cut away and the clips close up. Beside it, the same video cut tall for Shorts and Reels, her face kept in the middle.",
  editor: {
    title: "Zeno editor",
    export: "Export",
    transcript: "transcript",
    /** What she says, a word at a time; the one struck through is cut from the video. */
    words: ["So", "three", "quarters,", "um,", "is", "0.75"],
    cut: 3,
    /** The caption under the video, and the word lit in it. */
    caption: ["three", "quarters"],
    lit: 1,
    tracks: ["screen", "camera", "voice"],
    /** Where the tall cut goes. */
    outputs: ["Shorts", "Reels"],
  },
  points: [
    { title: "Cut by deleting words", text: "Delete a word in the transcript and it is gone from the video. Every “um” and long pause can go at once." },
    { title: "Captions, word by word", text: "Made from what you said and lit up a word at a time, in the style you choose." },
    { title: "Tall, with you in frame", text: "A 9:16 cut for Shorts and Reels that follows your face across the frame." },
    { title: "Zooms where you click", text: "On a screen recording, the view moves in where you click, and the cursor glides instead of jumping." },
  ],
} as const;

export const who = {
  id: "who",
  title: "For anyone who explains the same thing twice",
  lead: "Teachers, creators, coaches, support teams: anybody whose job is showing someone how. Teach it live or record it once, and send the link every time the question comes back.",
  people: [
    { role: "Teachers", line: "The lesson, for whoever missed it.", peep: "peep-1", tone: "butter" },
    { role: "Course creators", line: "Lessons people pay to watch.", peep: "peep-32", tone: "sky" },
    { role: "Coaches", line: "Feedback they can replay.", peep: "peep-24", tone: "lilac" },
    { role: "Support teams", line: "The fix, shown once.", peep: "peep-6", tone: "sage" },
    { role: "Engineers", line: "A walkthrough instead of a meeting.", peep: "peep-92", tone: "blush" },
    { role: "Students", line: "Show your working.", peep: "peep-61", tone: "sky" },
    { role: "Streamers", line: "Live on three platforms at once.", peep: "peep-87", tone: "butter" },
    { role: "Families", line: "How to set up the new phone, again.", peep: "peep-5", tone: "lilac" },
  ],
} as const;

/** Comments pinned to a moment (docs/backend.md, "Comments and reactions"). */
export const comments = {
  id: "comments",
  title: "Questions land on the second they are about",
  lead: "Anyone signed in can comment at the exact moment in the video, or leave a quick reaction. Turn comments off whenever you like; nothing that was said is deleted.",
  player: {
    title: "Fractions, lesson 4",
    length: "4:12",
  },
  /** Where each one sits on the timeline, in seconds of a 252-second video. */
  thread: [
    { at: 42, time: "0:42", name: "Amara", text: "Could you slow down here? Lost you at the second step.", peep: "peep-16" },
    { at: 97, time: "1:37", name: "", text: "👏 👏", peep: "" },
    { at: 185, time: "3:05", name: "Tomás", text: "This is the bit I needed. Thank you!", peep: "peep-34" },
  ],
  total: 252,
} as const;

/**
 * The rest of Zeno, each a frame of its own: the desktop studio (plan v2, M2 and M5: Windows and
 * Mac, phone as a camera with no app), meetings (M5: live calls recorded to the library) and courses
 * (built: docs/backend.md). The drawings are in Library.tsx, in this order.
 */
export const library = {
  id: "library",
  title: "One library for all of it",
  lead: "Recordings, streams and calls land in the same library, and each one is shared with the same kind of link.",
  items: [
    { title: "A desktop studio", text: "For Windows and Mac. Use any camera, your phone included: scan a code and it is a camera, with no app to install." },
    { title: "Meetings", text: "Call a student, a small group or your team. The call is recorded straight into your library, ready to share." },
    { title: "Courses", text: "Put recordings in a course and charge for it. Every payment is applied exactly once, and payouts come to you." },
  ],
  /** Words inside the drawings. */
  studio: { scan: "scan to join" },
  meeting: { rec: "REC", saved: "saved to your library" },
  /** No price on it: the page is not tied to one currency. */
  course: { title: "Fractions", lessons: ["What a fraction is", "Halves and quarters", "Adding them"], buy: "Buy the course" },
} as const;

/** Each one is measured, and where it was measured is in the doc named in `source`. */
export const measured = {
  id: "measured",
  title: "What we measured",
  lead: "Each of these comes from a test we run, not from a hope.",
  items: [
    { value: "0.18 s", text: "from pressing stop to the link on your clipboard (176 to 184 ms in the end-to-end test).", source: "docs/extension.md" },
    { value: "1 s", text: "the most a crash can cost you: each second is written to disk as you record.", source: "docs/extension.md" },
    { value: "3.7 s", text: "from the end of a 60-second upload to a video that plays.", source: "docs/backend.md" },
    { value: "5 sizes", text: "144p, 240p, 360p, 480p and 720p, plus audio only, never above what you recorded.", source: "docs/backend.md" },
    { value: "30 s", text: "for a revoked link to stop someone already watching. New viewings stop at once.", source: "README.md" },
    { value: "Once", text: "every payment is applied exactly once, however many times it is retried.", source: "README.md" },
  ],
} as const;

export const faq = {
  id: "faq",
  title: "Questions",
  items: [
    {
      q: "Do the people watching need an account?",
      a: "No. Anyone with the link can watch in their browser. To leave a comment, they sign in.",
    },
    {
      q: "What can I record with?",
      a: "The Zeno studio for Windows and Mac, or the Zeno extension in Chrome, Edge or Brave. Watching works in any modern browser, on a phone too.",
    },
    {
      q: "What if my browser crashes in the middle?",
      a: "Each second is written to disk as you record, so at most the last second is lost. Next time you open Zeno, it offers to finish the upload.",
    },
    {
      q: "What quality do viewers get?",
      a: "Every video is made at 144p, 240p, 360p, 480p and 720p (never above what you recorded), plus audio only, so a slow connection still plays it.",
    },
    {
      q: "Can I stop someone from watching?",
      a: "Revoke the link: no new viewing can start, and one already playing stops within 30 seconds. A link can also have a password or an expiry date.",
    },
    {
      q: "Where can I stream live?",
      a: "From the Zeno studio to YouTube, Twitch and Instagram at once, anywhere that gives you a stream key, or a Zeno link that anyone can watch without an account. You tick where each stream goes, and the recording lands in your library.",
    },
    {
      q: "Can I use my phone as a camera?",
      a: "Yes. Scan the code the studio shows with your phone, and it joins as a camera, with no app to install.",
    },
    {
      q: "Can I edit what I recorded?",
      a: "Yes. Delete words in the transcript to cut the video, add captions, and make a tall version for Shorts and Reels.",
    },
    {
      q: "Can I sell my lessons?",
      a: "Yes. Put recordings in a course and charge for it. Payments, refunds and payouts go through a ledger that applies each payment exactly once.",
    },
  ],
} as const;

export const closing = {
  title: "Record it once.",
  lead: "Then send the link every time the question comes back.",
  primary: "Get started",
} as const;

export const footer = {
  credits:
    "Drawings: Open Peeps and Open Doodles by Pablo Stanley, in the public domain. Lettering: Shantell Sans by Shantell Martin and Atkinson Hyperlegible Next by the Braille Institute, under the SIL Open Font License.",
  copyright: "© 2026 Zeno",
} as const;
