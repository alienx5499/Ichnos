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

const store = new Map();
Object.assign(globalThis, {
  document: { createElement: element, createTextNode: () => ({}), body: element() },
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
