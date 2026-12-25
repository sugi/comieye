import assert from "node:assert/strict";
import { test, type TestContext } from "node:test";
import { queue } from "./queue.ts";

/** Answers the requests of a queue with their paths, one for each call of `answer`. `heard` notes requests and callbacks. */
function setup(t: TestContext) {
  const heard: string[] = [], waiting: ((status: number) => void)[] = [];
  t.mock.method(globalThis, "fetch", (path: string, { method, body }: RequestInit) => {
    heard.push(`${method} ${path}${body ? ` ${body}` : ""}`);
    return new Promise((ok) => waiting.push((status) => ok(Response.json({ error: "full" }, { status }))));
  });
  const pause = (ms = 0) => new Promise((ok) => setTimeout(ok, ms));
  const changes = queue("/book", (_, key) => heard.push(`stored ${key}`), (e) => heard.push(e ? `failed: ${e.message}` : "done"));
  return { changes, heard, pause, answer: async (status = 200) => { waiting.shift()!(status); await pause(5); } };
}

test("changes are stored one after another, each with its last value", async (t) => {
  const { changes, heard, pause, answer } = setup(t);
  changes.change("a", 1);
  await pause(5);
  changes.change("b", 2);
  changes.change("a", undefined);
  changes.change("b", 3);
  await answer();
  await answer();
  assert.deepEqual([...changes.waiting], [["a", undefined]]);
  await answer();
  assert.deepEqual(heard, ["PUT /api/book/a 1", "stored a", "PUT /api/book/b 3", "stored b", "DELETE /api/book/a", "stored a", "done"]);
});

test("a failure holds back nothing, and is told once nothing waits any more", async (t) => {
  const { changes, heard, pause, answer } = setup(t);
  changes.change("a", 1);
  changes.change("b", 2);
  await pause(5);
  await answer(500);
  await answer();
  changes.change("a", 1);
  await pause(5);
  await answer();
  assert.deepEqual(heard, ["PUT /api/book/a 1", "PUT /api/book/b 2", "stored b", "failed: full", "PUT /api/book/a 1", "stored a", "done"]);
});

test("closing stores what waits for the end of a pause, and calls nobody back", async (t) => {
  const { changes, heard, pause, answer } = setup(t);
  changes.change("a", 1, 60_000);
  await pause(5);
  assert.deepEqual(heard, []);
  changes.close();
  await pause(5);
  await answer();
  assert.deepEqual(heard, ["PUT /api/book/a 1"]);
});
