// Run with: node --test playground/protocol.test.js
import { test } from "node:test";
import assert from "node:assert/strict";
import { client, reply } from "./protocol.js";

// Stands in for a Worker: records posts, answers when the test says so.
function fakeWorker() {
  return {
    posts: [],
    postMessage(message, transfer) {
      this.posts.push({ message, transfer });
    },
    answer(data) {
      this.onmessage({ data });
    },
  };
}

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

test("reply returns the analysis JSON under the request id", async () => {
  const seen = [];
  const run = (name, bytes) => {
    seen.push([name, [...bytes]]);
    return '{"ok":true}';
  };
  const buffer = new Uint8Array([1, 2, 3]).buffer;
  assert.deepEqual(await reply(run, { id: 7, name: "a.kev", buffer }), { id: 7, json: '{"ok":true}' });
  assert.deepEqual(seen, [["a.kev", [1, 2, 3]]]);
});

test("reply turns a thrown error into its message", async () => {
  const fail = () => {
    throw new Error("not a kev trace");
  };
  const buffer = new ArrayBuffer(0);
  assert.deepEqual(await reply(fail, { id: 1, name: "x", buffer }), { id: 1, error: "not a kev trace" });
  const failText = async () => {
    throw "wasm failed to start";
  };
  assert.deepEqual(await reply(failText, { id: 2, name: "x", buffer }), { id: 2, error: "wasm failed to start" });
});

test("client transfers the bytes and resolves with the JSON", async () => {
  const worker = fakeWorker();
  const analyse = client(worker);
  const buffer = new ArrayBuffer(4);
  const result = analyse("a.kev", Promise.resolve(buffer));
  await tick();
  const [{ message, transfer }] = worker.posts;
  assert.deepEqual(message, { id: message.id, name: "a.kev", buffer });
  assert.deepEqual(transfer, [buffer]);
  worker.answer({ id: message.id, json: "{}" });
  assert.equal(await result, "{}");
});

test("client rejects with the worker's error message", async () => {
  const worker = fakeWorker();
  const result = client(worker)("junk.bin", Promise.resolve(new ArrayBuffer(1)));
  await tick();
  worker.answer({ id: worker.posts[0].message.id, error: "bad magic" });
  await assert.rejects(result, { message: "bad magic" });
});

test("client rejects if the bytes cannot be read", async () => {
  const worker = fakeWorker();
  const result = client(worker)("gone.kev", Promise.reject(new Error("sample not found (HTTP 404)")));
  await assert.rejects(result, { message: "sample not found (HTTP 404)" });
  assert.equal(worker.posts.length, 0);
});

test("a newer load makes an older result stale", async () => {
  const worker = fakeWorker();
  const analyse = client(worker);
  const first = analyse("big.kev", Promise.resolve(new ArrayBuffer(8)));
  await tick();
  const second = analyse("small.kev", Promise.resolve(new ArrayBuffer(2)));
  await tick();
  const [a, b] = worker.posts.map((p) => p.message.id);
  worker.answer({ id: a, error: "late failure" });
  worker.answer({ id: b, json: '"small"' });
  assert.equal(await first, null);
  assert.equal(await second, '"small"');
});

test("bytes that arrive after a newer load are never posted", async () => {
  const worker = fakeWorker();
  const analyse = client(worker);
  let deliver;
  const first = analyse("slow.kev", new Promise((resolve) => (deliver = resolve)));
  const second = analyse("fast.kev", Promise.resolve(new ArrayBuffer(2)));
  await tick();
  deliver(new ArrayBuffer(8));
  assert.equal(await first, null);
  assert.deepEqual(
    worker.posts.map((p) => p.message.name),
    ["fast.kev"],
  );
  worker.answer({ id: worker.posts[0].message.id, json: "{}" });
  assert.equal(await second, "{}");
});

test("a worker that fails to start rejects the waiting load", async () => {
  const worker = fakeWorker();
  const result = client(worker)("a.kev", Promise.resolve(new ArrayBuffer(1)));
  await tick();
  worker.onerror({ message: "SyntaxError in worker" });
  await assert.rejects(result, { message: "SyntaxError in worker" });
});
