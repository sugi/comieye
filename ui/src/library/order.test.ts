import assert from "node:assert/strict";
import { test } from "node:test";
import { orderIn } from "./order.ts";

test("the order is found among other cookies, and a damaged one is ignored", () => {
  assert.deepEqual(orderIn("comieye-order=read-down"), { sort: "read", descending: true });
  assert.deepEqual(orderIn("a=1; comieye-order=size-up; b=2"), { sort: "size", descending: false });
  for (const c of ["", "comieye-order=", "comieye-order=read", "comieye-order=toString-up", "x-comieye-order=read-up", "comieye-order=read-upper"]) {
    assert.deepEqual(orderIn(c), {}, c);
  }
});
