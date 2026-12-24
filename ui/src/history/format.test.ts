import assert from "node:assert/strict";
import { test } from "node:test";
import { duration, monthStarts } from "./format.ts";

test("months start at midnight in the time zone of the user", () => {
  const before = process.env.TZ;
  try {
    for (const [zone, expected] of [
      ["Asia/Tokyo", ["2025-10-31T15:00Z", "2025-11-30T15:00Z", "2025-12-31T15:00Z", "2026-01-31T15:00Z"]],
      // Summer time ends on 2 November.
      ["America/New_York", ["2025-11-01T04:00Z", "2025-12-01T05:00Z", "2026-01-01T05:00Z", "2026-02-01T05:00Z"]],
    ] as const) {
      process.env.TZ = zone;
      const starts = monthStarts(Date.parse("2025-11-15T12:00Z"), Date.parse("2026-01-20T12:00Z"));
      assert.deepEqual(starts, expected.map((s) => Date.parse(s)), zone);
    }
    process.env.TZ = "Asia/Tokyo";
    // Already the next month in Tokyo, and exactly at its start.
    const at = Date.parse("2025-10-31T15:00Z");
    assert.deepEqual(monthStarts(at, at), [at, Date.parse("2025-11-30T15:00Z")]);
    assert.equal(monthStarts(at - 1, at).length, 3);
  } finally {
    if (before === undefined) delete process.env.TZ;
    else process.env.TZ = before;
  }
});

test("durations are given in minutes and hours", () => {
  const minute = 60_000;
  assert.deepEqual([0, 0.9 * minute, minute, 59.9 * minute, 60 * minute, 125 * minute].map(duration),
    ["under 1 min", "under 1 min", "1 min", "59 min", "1 h 0 min", "2 h 5 min"]);
});

test("a time that is no date does not go on forever", () => {
  assert.equal(monthStarts(-Number.MAX_SAFE_INTEGER, Date.now()).length, 1);
});
