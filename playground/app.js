// Loads a trace, hands its bytes to the analysis compiled to WebAssembly and
// renders the report blocks it returns. Trace text is only ever set as
// textContent, never as markup.
import init, { analyze } from "./pkg/ichnos_wasm.js";

const $ = (id) => document.getElementById(id);
const ready = init();
let lastSummary = null;

function el(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}

function table({ header, rows }) {
  const wrap = el("div", undefined, "scroll");
  wrap.tabIndex = 0;
  const t = wrap.appendChild(el("table"));
  const head = t.createTHead().insertRow();
  header.forEach((h) => head.appendChild(el("th", h)).setAttribute("scope", "col"));
  const body = t.createTBody();
  rows.forEach((r) => {
    const tr = body.insertRow();
    r.forEach((cell) => tr.appendChild(el("td", cell, cell === "FAIL" ? "fail" : "")));
  });
  return wrap;
}

function render(target, blocks) {
  target.replaceChildren();
  let section = target;
  for (const { kind, value } of blocks) {
    if (kind === "title") target.appendChild(el("h2", value));
    else if (kind === "heading") {
      section = target.appendChild(el("section"));
      section.appendChild(el("h3", value));
    } else if (kind === "line") section.appendChild(el("p", value));
    else section.appendChild(table(value));
  }
}

function cards(s) {
  const m = s.markers;
  // empty lists are left out of the JSON
  const count = (list) => (list || []).length;
  const items = [
    ["inversions", "Priority inversions", count(s.inversions), count(s.inversions) > 0],
    ["sem", "Semaphore stalls", count(s.sem_stalls), count(s.sem_stalls) > 0],
    ["ipc", "Message-passing inversions", count(s.ipc_inversions), count(s.ipc_inversions) > 0],
    ["boosts", "Inheritance boosts", count(s.boosts) + count(s.ipc_boosts), false],
    ["misses", "Deadline misses", m.loops ? `${m.deadline_misses} of ${m.loops}` : "-", m.deadline_misses > 0],
  ];
  $("cards").replaceChildren(
    ...items.map(([key, label, value, bad]) => {
      const card = el("div", undefined, "card");
      card.dataset.key = key;
      card.append(el("dt", label), el("dd", String(value), bad ? "bad" : ""));
      return card;
    }),
  );
}

function show(name, json) {
  const result = JSON.parse(json);
  lastSummary = { name, summary: result.summary };
  const verdict = $("verdict");
  verdict.className = `verdict ${result.passed ? "pass" : "fail"}`;
  verdict.textContent = `inversion ${result.gate[0].value}`;
  cards(result.summary);
  render($("report"), result.report);
  render($("gate"), result.gate);
  $("result").hidden = false;
}

async function load(name, bytesPromise) {
  const status = $("status");
  status.className = "status";
  status.textContent = `Analysing ${name}...`;
  try {
    const [bytes] = await Promise.all([bytesPromise, ready]);
    show(name, analyze(name, new Uint8Array(bytes)));
    status.textContent = `Analysed ${name} in your browser.`;
  } catch (err) {
    $("result").hidden = true;
    status.className = "status error";
    status.textContent = `Could not analyse ${name}: ${err.message || err}`;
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

function download() {
  const { name, summary } = lastSummary;
  const blob = new Blob([JSON.stringify(summary, null, 2)], { type: "application/json" });
  const a = el("a");
  a.href = URL.createObjectURL(blob);
  a.download = name.replace(/\.kev$/i, "") + ".json";
  a.click();
  URL.revokeObjectURL(a.href);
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
$("json").addEventListener("click", download);
