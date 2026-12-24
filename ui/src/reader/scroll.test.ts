import assert from "node:assert/strict";
import { test } from "node:test";
import { advance, offsetAt, partOf, place, start } from "./scroll.ts";
import { Pace } from "./hold.ts";

const view = { w: 100, h: 100 };

test("reading order through a page larger than the window", () => {
  const page = { w: 150, h: 180 };
  for (const [rtl, first, second] of [[true, 50, 0], [false, 0, 50]] as const) {
    let at = start(page, view, rtl, true);
    const seen = [at];
    for (let next; (next = advance(at, page, view, rtl, true)); at = next) seen.push(next);
    assert.deepEqual(seen, [{ x: first, y: 0 }, { x: first, y: 80 }, { x: second, y: 0 }, { x: second, y: 80 }]);
    let back = start(page, view, rtl, false);
    const reverse = [back];
    for (let next; (next = advance(back, page, view, rtl, false)); back = next) reverse.push(next);
    assert.deepEqual(reverse, seen.toReversed());
  }
});

test("a page that fits is centred on whole pixels and has nothing to scroll", () => {
  const page = { w: 61, h: 100 };
  assert.deepEqual(place({ x: 0, y: 0 }, page, view), { x: 19, y: 0 });
  assert.equal(advance({ x: 0, y: 0 }, page, view, true, true), null);
});

test("the place on a page stays the same when page and window change their size", () => {
  const page = { w: 300, h: 500 }, larger = { w: 900, h: 1500 };
  const moved = (o: { x: number; y: number }, from: typeof view, to: typeof view, rtl = true) => offsetAt(partOf(o, page, from, rtl), larger, to);
  assert.deepEqual(moved({ x: 50, y: 100 }, view, view), { x: 200, y: 350 });
  for (const forward of [true, false]) {
    assert.deepEqual(moved(start(page, view, true, forward), view, { w: 200, h: 100 }), start(larger, { w: 200, h: 100 }, true, forward));
  }
  // The whole page was visible, so there is no place to keep.
  for (const rtl of [true, false]) assert.deepEqual(moved({ x: 0, y: 0 }, { w: 300, h: 500 }, view, rtl), start(larger, view, rtl, true));
  assert.deepEqual(offsetAt({ x: 0.5, y: 0.5 }, page, { w: 400, h: 600 }), { x: 0, y: 0 });
});

test("the pace makes up for short delays only", () => {
  const p = new Pace(0, 50);
  assert.ok(p.isDue(0));
  p.shown(0, 1);
  assert.ok(!p.isDue(19) && p.isDue(20));
  p.shown(33, 1);
  assert.ok(p.isDue(40));
  p.shown(1000, 1);
  assert.ok(p.isDue(1000));
  for (let i = 0; i < 6; i++) p.shown(1000, 1);
  assert.ok(!p.isDue(1000));
  const spreads = new Pace(0, 50);
  spreads.shown(0, 2);
  assert.ok(!spreads.isDue(39) && spreads.isDue(40));
});
