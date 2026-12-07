// Run with: node --test playground/loader.test.js
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync } from "./pkg/ichnos_wasm.js";
import { intro } from "./loader.js";

initSync({ module: readFileSync(new URL("./pkg/ichnos_wasm_bg.wasm", import.meta.url)) });

// Just enough DOM for the overlay: elements that hold children and styles.
function element() {
  return {
    style: { setProperty() {} },
    classList: { add() {} },
    setAttribute() {},
    appendChild(child) {
      return child;
    },
    querySelector: () => element(),
    replaceChildren() {},
    remove() {},
  };
}

// A class list with the three calls the page makes.
function classes() {
  const set = new Set(["intro-pending"]);
  return { add: (c) => set.add(c), remove: (c) => set.delete(c), has: (c) => set.has(c) };
}

const store = new Map();
Object.assign(globalThis, {
  document: {
    createElement: element,
    createTextNode: () => ({}),
    body: element(),
    documentElement: { classList: classes() },
  },
  sessionStorage: {
    getItem: (key) => store.get(key) ?? null,
    setItem: (key, value) => store.set(key, value),
  },
  innerWidth: 1024,
  matchMedia: () => ({ matches: true }),
  requestAnimationFrame: () => 0,
  cancelAnimationFrame() {},
});

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

test("a failed load leaves the intro unseen, so a reload plays it", async () => {
  store.clear();
  intro(Promise.reject(new Error("no wasm")));
  await settle();
  assert.equal(store.size, 0);
});

test("a load that succeeds marks the intro seen", async () => {
  store.clear();
  intro(Promise.resolve());
  await settle();
  assert.equal(store.get("ichnos-intro-seen"), "1");
});

test("the intro stops hiding the page once its overlay is up", async () => {
  store.clear();
  const classes = globalThis.document.documentElement.classList;
  classes.add("intro-pending");
  intro(Promise.resolve());
  assert.equal(classes.has("intro-pending"), false);
});

test("a seen intro reveals the page straight away", async () => {
  store.set("ichnos-intro-seen", "1");
  const classes = globalThis.document.documentElement.classList;
  classes.add("intro-pending");
  intro(Promise.resolve());
  assert.equal(classes.has("intro-pending"), false);
});
