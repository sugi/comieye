import assert from "node:assert/strict";
import { test } from "node:test";
import { Loader } from "./loader.ts";

const settle = () => new Promise((ok) => setTimeout(ok, 5));

function frame(unit: number, bytes: number, pixels = 1) {
  const header = new TextEncoder().encode(JSON.stringify({ unit, w: pixels, h: 1, pages: [] }));
  const out = new Uint8Array(8 + header.length + bytes), v = new DataView(out.buffer);
  v.setUint32(0, header.length, true);
  out.set(header, 4);
  v.setUint32(4 + header.length, bytes, true);
  return out;
}

/** A server that sends units on request and remembers what it was asked for. It breaks off before the unit `broken`. */
function setup({ count = 100, bytes = 10, keep = 1000, idle = 1000, decoded = 1000, pixels = (_unit: number): number => 1, broken = -1 } = {}) {
  const measured: string[] = [];
  const network = {
    turned: () => { measured.push("turn"); },
    received: () => {},
    finished: (size: number) => { measured.push(`page ${size}`); },
  };
  const opened: string[] = [], sent: number[] = [], closed: number[] = [], errors: string[] = [];
  let decodes = 0;
  const loader = new Loader({
    ahead: 4, keep, decoded, idle, network,
    changed: (e) => { if (e) errors.push(e.message); },
    decode: async () => { decodes++; return { close() {} } as ImageBitmap; },
    open: async (unit, forward, signal) => {
      opened.push(`${unit}${forward ? "+" : "-"}`);
      let next = unit;
      return new ReadableStream<Uint8Array>({
        start(c) { signal.addEventListener("abort", () => { closed.push(unit); c.error(new Error("aborted")); }); },
        pull(c) {
          if (next < 0 || next >= count) return c.close();
          if (next === broken) return c.error(new Error("lost"));
          sent.push(next);
          const f = frame(next, bytes, pixels(next));
          c.enqueue(f.slice(0, 7));
          c.enqueue(f.slice(7));
          next += forward ? 1 : -1;
        },
      }, { highWaterMark: 0 });
    },
  });
  return { loader, opened, sent, closed, errors, decodes: () => decodes, count, measured };
}

test("reads only the look-ahead window and goes on when the position moves", async () => {
  const s = setup();
  s.loader.move(0, true, s.count);
  await settle();
  assert.deepEqual(s.sent, [0, 1, 2, 3, 4]);
  assert.ok(s.loader.take(0));
  s.loader.move(1, true, s.count);
  await settle();
  assert.deepEqual(s.sent, [0, 1, 2, 3, 4, 5]);
  assert.deepEqual(s.opened, ["0+"]);
});

test("a jump closes the stream and starts at the target", async () => {
  const s = setup();
  s.loader.move(0, true, s.count);
  await settle();
  s.loader.move(50, true, s.count);
  await settle();
  assert.deepEqual(s.opened, ["0+", "50+"]);
  assert.deepEqual(s.closed, [0]);
  assert.deepEqual(s.sent.slice(5), [50, 51, 52, 53, 54]);
  assert.ok(s.loader.has(50) && !s.loader.has(0));
  assert.deepEqual(s.errors, []);
});

test("a short jump reads on instead of starting again", async () => {
  const s = setup();
  s.loader.move(0, true, s.count);
  await settle();
  s.loader.move(8, true, s.count);
  await settle();
  assert.deepEqual(s.opened, ["0+"]);
  assert.ok(s.loader.has(8) && s.loader.has(12));
});

test("going back uses kept pages before it asks for earlier ones", async () => {
  const s = setup();
  s.loader.move(20, true, s.count);
  await settle();
  for (let u = 21; u <= 26; u++) {
    s.loader.move(u, true, s.count);
    await settle();
  }
  s.loader.move(25, false, s.count);
  await settle();
  assert.deepEqual(s.opened, ["20+"]);
  s.loader.move(23, false, s.count);
  await settle();
  assert.deepEqual(s.opened, ["20+", "19-"]);
  assert.ok(s.loader.has(23) && s.loader.has(19));
});

test("kept pages stay within the memory limit", async () => {
  const s = setup({ bytes: 100, keep: 1000 });
  for (let u = 0; u < 40; u++) {
    s.loader.move(u, true, s.count);
    await settle();
  }
  const before = s.sent.length;
  s.loader.move(34, false, s.count);
  await settle();
  assert.ok(s.loader.has(34));
  s.loader.move(5, false, s.count);
  await settle();
  assert.deepEqual(s.sent.slice(before).includes(5), true);
});

test("the end of the book is not an error", async () => {
  const s = setup({ count: 3 });
  s.loader.move(0, true, 3);
  await settle();
  s.loader.move(2, true, 3);
  await settle();
  assert.ok(s.loader.has(2));
  assert.deepEqual([s.opened, s.errors], [["0+"], []]);
});

test("a stream that is not read for a while is closed, and opened again when needed", async () => {
  const s = setup({ idle: 10 });
  s.loader.move(0, true, s.count);
  await new Promise((ok) => setTimeout(ok, 40));
  assert.deepEqual(s.closed, [0]);
  s.loader.move(3, true, s.count);
  await settle();
  assert.deepEqual(s.opened, ["0+", "5+"]);
  assert.ok(s.loader.has(7));
});

test("a reset drops results of the old settings", async () => {
  const s = setup();
  s.loader.move(0, true, s.count);
  await settle();
  s.loader.reset();
  assert.ok(!s.loader.has(0));
  s.loader.move(0, true, s.count);
  await settle();
  assert.ok(s.loader.has(0));
  assert.equal(s.decodes(), 10);
});

test("a restart asks again for the pages that are missing, and keeps the others", async () => {
  const s = setup();
  s.loader.move(0, true, s.count);
  await settle();
  assert.ok(s.loader.isComplete);
  s.loader.restart();
  await settle();
  assert.deepEqual([s.opened, s.closed], [["0+"], [0]]);
  s.loader.move(2, true, s.count);
  s.loader.restart();
  assert.ok(!s.loader.isComplete);
  await settle();
  assert.deepEqual(s.opened, ["0+", "5+", "5+"]);
  assert.ok(s.loader.isComplete && s.loader.has(2) && s.loader.has(6));
  assert.deepEqual(s.errors, []);
});

test("turns and complete pages are reported for measuring the network", async () => {
  const s = setup();
  s.loader.move(0, true, s.count);
  await settle();
  s.loader.move(0, true, s.count);
  s.loader.move(1, true, s.count);
  await settle();
  assert.deepEqual(s.measured, [...Array<string>(5).fill("page 10"), "turn", "page 10"]);
});

test("a unit is decoded once while it is shown, and again when it is shown later", async () => {
  const s = setup();
  s.loader.move(0, true, s.count);
  await settle();
  assert.equal(s.decodes(), 5);
  s.loader.take(0);
  s.loader.move(0, true, s.count);
  await settle();
  assert.equal(s.decodes(), 5);
  s.loader.move(1, true, s.count);
  await settle();
  assert.equal(s.decodes(), 6);
  s.loader.take(1);
  s.loader.move(1, true, s.count);
  s.loader.move(0, false, s.count);
  await settle();
  assert.ok(s.loader.has(0));
  assert.equal(s.decodes(), 7);
});

/** Units that are ready to be shown. */
const ready = (loader: Loader) => Array.from({ length: 100 }, (_, i) => i).filter((u) => loader.has(u));

test("decoded units stay within their limit, and later ones follow as the position moves", async () => {
  // Each unit takes 400 bytes.
  const s = setup({ decoded: 1300, pixels: () => 100 });
  s.loader.move(10, true, s.count);
  await settle();
  assert.deepEqual(ready(s.loader), [10, 11, 12]);
  assert.deepEqual(s.sent, [10, 11, 12, 13, 14]);
  assert.ok(s.loader.isComplete);
  // The unit on screen takes no room.
  s.loader.take(10);
  s.loader.move(10, true, s.count);
  await settle();
  assert.deepEqual(ready(s.loader), [11, 12, 13]);
  s.loader.move(11, true, s.count);
  await settle();
  assert.deepEqual(ready(s.loader), [11, 12, 13]);
  s.loader.move(11, false, s.count);
  await settle();
  assert.deepEqual(ready(s.loader), [9, 10, 11]);
});

test("the default limit has room for all units ahead that fill a window of 3840x2160", async () => {
  const s = setup({ decoded: 256 * 2 ** 20 * 3 / 4, pixels: () => 3840 * 2160 });
  s.loader.move(10, true, s.count);
  await settle();
  assert.deepEqual(ready(s.loader), [10, 11, 12, 13, 14]);
});

test("the next unit is decoded even when it alone is above the limit", async () => {
  const s = setup({ decoded: 10, pixels: () => 100 });
  for (const forward of [true, false]) {
    s.loader.move(10, forward, s.count);
    await settle();
    assert.deepEqual(ready(s.loader), forward ? [10, 11] : [9, 10]);
  }
});

test("a large unit takes the room of several small ones", async () => {
  const s = setup({ decoded: 1000, pixels: (u) => (u === 12 ? 200 : 10) });
  s.loader.move(10, true, s.count);
  await settle();
  assert.deepEqual(ready(s.loader), [10, 11, 12, 13, 14]);
  const t = setup({ decoded: 700, pixels: (u) => (u === 12 ? 200 : 10) });
  t.loader.move(10, true, t.count);
  await settle();
  assert.deepEqual(ready(t.loader), [10, 11]);
});

test("a failure is reported only when the unit at the position is missing, and the next move tries again", async () => {
  const s = setup({ broken: 3 });
  s.loader.move(0, true, s.count);
  await settle();
  assert.deepEqual([ready(s.loader), s.errors], [[0, 1, 2], []]);
  assert.ok(s.loader.isStuckBefore(3) && !s.loader.isStuckBefore(2));
  assert.ok(s.loader.isComplete);
  s.loader.move(2, true, s.count);
  await settle();
  assert.deepEqual([s.opened, s.errors], [["0+", "3+"], []]);
  s.loader.move(3, true, s.count);
  await settle();
  assert.deepEqual([s.opened, s.errors], [["0+", "3+", "3+"], ["lost"]]);
});
