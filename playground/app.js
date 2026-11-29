// Loads a trace, hands its bytes to the analysis compiled to WebAssembly and
// renders the report blocks it returns. Trace text is only ever set as
// textContent, never as markup.
import init from "./pkg/ichnos_wasm.js";
import { intro, loader } from "./loader.js";
import { client } from "./protocol.js";

const $ = (id) => document.getElementById(id);
// The page's own wasm instance only draws the loader's splash frames.
const ready = init();
const analyse = client(new Worker(new URL("./worker.js", import.meta.url), { type: "module" }));

function el(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}

// failed[i]: the gate marks row i's result cell
function table({ header, rows }, failed = []) {
  const wrap = el("div", undefined, "scroll");
  wrap.tabIndex = 0;
  const t = wrap.appendChild(el("table"));
  const head = t.createTHead().insertRow();
  header.forEach((h) => head.appendChild(el("th", h)).setAttribute("scope", "col"));
  const body = t.createTBody();
  rows.forEach((r, i) => {
    const tr = body.insertRow();
    r.forEach((cell, j) => tr.appendChild(el("td", cell, failed[i] && j === 0 ? "fail" : "")));
  });
  return wrap;
}

function render(target, blocks, failed) {
  target.replaceChildren();
  let section = target;
  for (const { kind, value } of blocks) {
    if (kind === "title") target.appendChild(el("h2", value));
    else if (kind === "heading") {
      section = target.appendChild(el("section"));
      section.appendChild(el("h3", value));
    } else if (kind === "line") section.appendChild(el("p", value));
    else section.appendChild(table(value, failed));
  }
}

function cards(items) {
  $("cards").replaceChildren(
    ...items.map(({ key, label, value, bad }) => {
      const card = el("div", undefined, "card");
      card.dataset.key = key;
      card.append(el("dt", label), el("dd", value, bad ? "bad" : ""));
      return card;
    }),
  );
}

function show(name, json) {
  const result = JSON.parse(json);
  const verdict = $("verdict");
  verdict.className = `verdict ${result.passed ? "pass" : "fail"}`;
  verdict.textContent = result.verdict;
  cards(result.cards);
  render($("report"), result.report);
  render($("gate"), result.gate, result.gate_failed);
  $("json").onclick = () => download(name, result.summary);
  $("result").hidden = false;
}

async function load(name, bytesPromise) {
  const status = $("status");
  status.className = "status";
  status.textContent = `Analysing ${name}...`;
  const done = loader(ready);
  try {
    const json = await analyse(name, bytesPromise);
    if (json === null) return; // a newer load owns the page now
    show(name, json);
    status.textContent = `Analysed ${name} in your browser.`;
  } catch (err) {
    $("result").hidden = true;
    status.className = "status error";
    status.textContent = `Could not analyse ${name}: ${err.message || err}`;
  } finally {
    done();
  }
}

function loadFile(file) {
  if (file) load(file.name, file.arrayBuffer());
}

function loadSample(name) {
  const bytes = fetch(`samples/${name}`).then((r) => {
    if (!r.ok) throw new Error(`sample not found (HTTP ${r.status})`);
    return r.arrayBuffer();
  });
  load(name, bytes);
}

function download(name, summary) {
  const blob = new Blob([JSON.stringify(summary, null, 2)], { type: "application/json" });
  const a = el("a");
  a.href = URL.createObjectURL(blob);
  a.download = name.replace(/\.kev$/i, "") + ".json";
  a.click();
  // revoking in the same task can cancel the download in some browsers
  setTimeout(() => URL.revokeObjectURL(a.href), 0);
}

const drop = $("drop");
$("file").addEventListener("change", (e) => {
  loadFile(e.target.files[0]);
  // Clear the input so picking the same file again fires change.
  e.target.value = "";
});
drop.addEventListener("dragover", (e) => {
  e.preventDefault();
  drop.classList.add("over");
});
drop.addEventListener("dragleave", () => drop.classList.remove("over"));
drop.addEventListener("drop", (e) => {
  e.preventDefault();
  drop.classList.remove("over");
  loadFile(e.dataTransfer.files[0]);
});
$("samples").addEventListener("click", (e) => {
  const button = e.target.closest("button[data-file]");
  if (button) loadSample(button.dataset.file);
});
intro(ready);

// ?loader=demo keeps the loader on screen, to look at it.
if (new URLSearchParams(location.search).get("loader") === "demo") loader(ready, 0);
