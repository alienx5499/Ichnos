// Runs the analysis compiled to WebAssembly off the page's thread, so the page
// and its loader keep drawing during a long analysis. The browser caches the
// .wasm, so this second instance does not download it again.
import init, { analyze } from "./pkg/ichnos_wasm.js";
import { reply } from "./protocol.js";

const ready = init();

self.onmessage = async ({ data }) => {
  const run = async (name, bytes) => {
    await ready;
    return analyze(name, bytes);
  };
  self.postMessage(await reply(run, data));
};
