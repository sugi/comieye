import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { isLoopback, Network } from "./network.ts";

const FULL = 1_200_000, CHUNK = 65_536;
const SHARES: Record<string, number> = { "1/90": 1, "1/75": 0.67, "0.75/70": 0.36, "0.5/65": 0.15, "0.35/60": 0.07 };

/** A reader on a network with a certain speed. Time goes on only through what it does. */
function setup(mbit: number, shortest = 20) {
  let now = 0;
  const speed = { mbit }, levels: string[] = [];
  const network = new Network({ shortest: () => shortest, now: () => now, changed: () => levels.push(name()) });
  const name = () => { const { scale, quality } = network.level; return `${scale}/${quality}`; };
  const ms = (bytes: number) => bytes * 8 / speed.mbit / 1000;
  return {
    network, speed, levels, level: name,
    wait: (time: number) => { now += time; },
    /** Loads one page. Ends early when the level changes, as the loader does. */
    load() {
      const before = levels.length, size = Math.round(FULL * SHARES[name()]!);
      for (let left = size - CHUNK; left > 0; left -= CHUNK) {
        const n = Math.min(left, CHUNK);
        now += ms(n);
        network.received(n, ms(n), Math.max(left - CHUNK, 0));
        if (levels.length > before) return;
      }
      network.finished(size);
    },
    turn: () => network.turned(),
    rest() {
      now += 1000 + ms(FULL);
      network.sharpened(FULL, { bytes: FULL, ms: ms(FULL) });
    },
  };
}

beforeEach(() => { Network.kept = 0; });

test("a held key on a slow network gets smaller pages until they arrive in time", () => {
  const s = setup(50);
  for (let i = 0; i < 100; i++) { s.load(); s.turn(); }
  assert.equal(s.level(), "0.35/60");
  assert.ok(s.levels.length >= 2 && s.levels.length <= 4, String(s.levels));
});

test("a fast network always gets full quality", () => {
  const s = setup(1000);
  for (let i = 0; i < 200; i++) { s.load(); s.turn(); }
  assert.deepEqual(s.levels, []);
});

test("somebody who reads slowly gets full quality also on a slower network", () => {
  const s = setup(20);
  for (let i = 0; i < 30; i++) { s.load(); s.wait(5000); s.turn(); }
  assert.deepEqual(s.levels, []);
});

test("a very slow network does not have to finish the first page", () => {
  const s = setup(1);
  s.load();
  assert.deepEqual(s.levels, ["0.35/60"]);
});

test("one interruption does not lower the quality", () => {
  const s = setup(1000);
  for (let i = 0; i < 20; i++) {
    if (i === 10) s.network.received(CHUNK, 90, 0);
    s.load();
    s.turn();
  }
  assert.deepEqual(s.levels, []);
});

test("quality comes back by one step for each page that is looked at", () => {
  const s = setup(1);
  s.load();
  s.speed.mbit = 200;
  for (const expected of ["0.5/65", "0.75/70", "1/75", "1/90", "1/90"]) {
    s.turn();
    s.rest();
    assert.equal(s.level(), expected);
  }
});

test("quality comes back only as far as pages still arrive in time", () => {
  const s = setup(1);
  s.load();
  // About 10 s for each page.
  for (let i = 0; i < 10; i++) { s.turn(); s.rest(); }
  assert.equal(s.level(), "0.75/70");
  for (let i = 0; i < 10; i++) { s.load(); s.turn(); }
  assert.equal(s.level(), "0.35/60");
});

test("the next book starts with the last level", () => {
  setup(1).load();
  assert.equal(setup(1).level(), "0.35/60");
});

test("names of this computer", () => {
  for (const host of ["localhost", "127.0.0.1", "127.1.2.3", "[::1]"]) assert.ok(isLoopback(host), host);
  for (const host of ["192.168.1.20", "comics.example.org", "[fd00::1]"]) assert.ok(!isLoopback(host), host);
});
