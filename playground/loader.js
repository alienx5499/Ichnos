// Shows the terminal's start splash over the page while a trace loads, once
// loading has taken long enough to notice. The frames come from the analysis
// module, so the page draws the same glyphs the terminal draws.
import { splash_frame, splash_frame_ms } from "./pkg/ichnos_wasm.js";

const DELAY = 300;
const MIN_SHOWN = 600;
const FADE = 150;
// How long the finished logo stays up before the intro fades into the page.
const INTRO_HOLD = 450;
const INTRO_SEEN = "ichnos-intro-seen";
// The terminal's medium and small logo with the lettering under it.
const WIDE = [97, 35];
const NARROW = [70, 28];

function mount(text = "Analysing trace…") {
  const overlay = document.createElement("div");
  overlay.className = "loader";
  overlay.setAttribute("role", "status");
  overlay.setAttribute("aria-live", "polite");
  const label = overlay.appendChild(document.createElement("span"));
  label.className = "visually-hidden";
  label.textContent = text;
  const pre = overlay.appendChild(document.createElement("pre"));
  pre.setAttribute("aria-hidden", "true");
  document.body.appendChild(overlay);
  return overlay;
}

const hex = (rgb) => `#${rgb.toString(16).padStart(6, "0")}`;

function run({ text, fg, bg }) {
  if (fg === null && bg === null) return document.createTextNode(text);
  const span = document.createElement("span");
  span.textContent = text;
  if (fg !== null) span.style.color = hex(fg);
  if (bg !== null) span.style.background = hex(bg);
  return span;
}

function fadeOut(node, stop) {
  stop();
  node.classList.add("out");
  setTimeout(() => node.remove(), FADE);
}

function paint(pre, grid) {
  pre.replaceChildren(...grid.lines.flatMap((spans) => [...spans.map(run), "\n"]));
}

// Plays the splash at the terminal's frame rate until it holds its last
// frame; with reduced motion it draws only that last frame. Calls `onEnd` once
// the last frame is drawn. Returns a stop.
function animate(pre, onEnd = () => {}) {
  const [cols, rows] = innerWidth < 720 ? NARROW : WIDE;
  pre.style.setProperty("--cols", cols);
  pre.style.setProperty("--rows", rows);
  const seed = crypto.getRandomValues(new Uint32Array(1))[0];
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const step = splash_frame_ms();
  // the finished logo: once it is drawn the loop ends
  const end = splash_frame(Number.MAX_SAFE_INTEGER, cols, rows, seed);
  let start = null;
  let shown = -1;
  let raf = 0;
  const tick = (now) => {
    start ??= now;
    const frame = Math.floor((now - start) / step);
    if (frame === shown) {
      raf = requestAnimationFrame(tick);
      return;
    }
    shown = frame;
    const json = still ? end : splash_frame(frame * step, cols, rows, seed);
    if (json === "null") return;
    paint(pre, JSON.parse(json));
    if (json !== end) raf = requestAnimationFrame(tick);
    else onEnd();
  };
  raf = requestAnimationFrame(tick);
  return () => cancelAnimationFrame(raf);
}

// Starts the clock for a load; the returned function ends it. The overlay
// shows only if the load is still running after `delay` ms, stays at least
// MIN_SHOWN ms once shown, then fades out and leaves the page.
export function loader(ready, delay = DELAY) {
  let overlay = null;
  let shownAt = 0;
  let stop = () => {};
  const timer = setTimeout(() => {
    overlay = mount();
    shownAt = performance.now();
    const pre = overlay.querySelector("pre");
    ready.then(() => {
      if (pre.isConnected) stop = animate(pre);
    }, () => {});
  }, delay);
  return () => {
    clearTimeout(timer);
    if (!overlay) return;
    const node = overlay;
    overlay = null;
    const wait = Math.max(0, MIN_SHOWN - (performance.now() - shownAt));
    setTimeout(() => fadeOut(node, stop), wait);
  };
}

function hasSeenIntro() {
  try {
    return Boolean(sessionStorage.getItem(INTRO_SEEN));
  } catch {
    // storage blocked: show the intro, it just may show again
    return false;
  }
}

function markIntroSeen() {
  try {
    sessionStorage.setItem(INTRO_SEEN, "1");
  } catch {
    // storage blocked: ignore
  }
}

// Plays the splash once per browser session on the first visit, then fades
// into the page. It cannot be skipped; with reduced motion it shows the
// finished logo still, for the same hold.
export function intro(ready) {
  const reveal = () => document.documentElement?.classList.remove("intro-pending");
  if (hasSeenIntro()) return reveal();
  const overlay = mount("Loading ichnos…");
  // the overlay now covers the page, so the page can stop hiding under it
  reveal();
  const pre = overlay.querySelector("pre");
  let stop = () => {};
  const leave = () => fadeOut(overlay, stop);
  // marked only once it can play, so a failed load shows it again on reload
  ready.then(() => {
    markIntroSeen();
    stop = animate(pre, () => setTimeout(leave, INTRO_HOLD));
  }, leave);
}
