// The messages between the page and the analysis worker. Request:
// {id, name, buffer}; response: {id, json} or {id, error}. No DOM, no wasm, so
// node can test it.

const message = (err) => err?.message || String(err);

// Worker side: runs one request through `run(name, bytes)` (which may be async
// or throw) and returns the response to post back.
export async function reply(run, { id, name, buffer }) {
  try {
    return { id, json: await run(name, new Uint8Array(buffer)) };
  } catch (err) {
    return { id, error: message(err) };
  }
}

// Page side: returns `analyse(name, bytesPromise)`, which resolves with the
// analysis JSON, rejects with the error the page shows, or resolves with null
// once a newer load has started (its result is stale and must not be shown).
export function client(worker) {
  let last = 0;
  const waiting = new Map();
  worker.onmessage = ({ data }) => {
    waiting.get(data.id)?.(data);
    waiting.delete(data.id);
  };
  worker.onerror = (event) => {
    const error = event.message || "the analysis worker could not start";
    for (const settle of waiting.values()) settle({ error });
    waiting.clear();
  };
  const ask = (id, name, buffer) =>
    new Promise((resolve) => {
      waiting.set(id, resolve);
      // transferred, not copied: the page has no further use for the bytes
      worker.postMessage({ id, name, buffer }, [buffer]);
    });
  return async (name, bytes) => {
    const id = ++last;
    const latest = () => id === last;
    try {
      const buffer = await bytes;
      if (!latest()) return null;
      const { json, error } = await ask(id, name, buffer);
      if (error !== undefined) throw new Error(error);
      return latest() ? json : null;
    } catch (err) {
      if (latest()) throw err;
      return null;
    }
  };
}
