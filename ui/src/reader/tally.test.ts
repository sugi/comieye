import assert from "node:assert/strict";
import { test } from "node:test";
import { Tally } from "./tally.ts";

const MINUTE = 60_000;
const pages = (t: Tally) => [...t.pages].sort((a, b) => a - b);

test("a page counts after one second on screen, and once in a session", () => {
  const t = new Tally(0);
  t.show([0], 0);
  t.show([1], 999);
  t.show([2], 1_999);
  t.advance(2_500);
  assert.deepEqual(pages(t), [1]);
  t.advance(2_999);
  assert.deepEqual(pages(t), [1, 2]);
  t.show([1], 3_000);
  t.advance(9_000);
  assert.deepEqual(pages(t), [1, 2]);
});

test("both pages of a spread count, and a page that stays on screen keeps its time", () => {
  const t = new Tally(0);
  t.show([3], 0);
  t.show([3, 4], 600);
  t.advance(1_000);
  assert.deepEqual(pages(t), [3]);
  t.advance(1_600);
  assert.deepEqual(pages(t), [3, 4]);
});

test("pages passed with a held key do not count, however slowly they come", () => {
  const t = new Tally(0);
  t.show([0], 0);
  t.input(5_000);
  for (let p = 1; p <= 5; p++) t.show([p], 5_000 + p * 1_500, true);
  t.advance(12_500, true);
  t.input(13_900, true);
  assert.deepEqual(pages(t), [0]);
  t.advance(14_000);
  assert.deepEqual(pages(t), [0, 5]);
});

test("time counts while the window is visible, and until a while after the last input", () => {
  const t = new Tally(0);
  t.show([0], 0);
  t.input(MINUTE);
  t.setVisible(false, 2 * MINUTE);
  t.advance(10 * MINUTE);
  assert.equal(t.activeMs, 2 * MINUTE);
  t.setVisible(true, 20 * MINUTE);
  t.advance(21 * MINUTE);
  assert.equal(t.activeMs, 3 * MINUTE);
  t.advance(60 * MINUTE);
  assert.equal(t.activeMs, 5 * MINUTE);
  t.input(61 * MINUTE);
  t.advance(62 * MINUTE);
  assert.equal(t.activeMs, 6 * MINUTE);
});

test("a hidden page does not count", () => {
  const t = new Tally(0);
  t.show([0], 0);
  t.setVisible(false, 500);
  t.advance(5_000);
  t.setVisible(true, 6_000);
  t.advance(6_900);
  assert.deepEqual(pages(t), []);
  t.advance(7_000);
  assert.deepEqual(pages(t), [0]);
});

test("a clock that is set back takes no time away", () => {
  const t = new Tally(10_000);
  t.show([0], 10_000);
  t.advance(12_000);
  t.advance(3_000);
  t.input(4_000);
  t.advance(5_000);
  assert.equal(t.activeMs, 4_000);
});
