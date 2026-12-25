import assert from "node:assert/strict";
import { test } from "node:test";
import { finder, keyOf, shown, type Keys } from "./keys.ts";

const press = (key: string, ...held: ("ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "isComposing")[]) => ({
  key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, isComposing: false,
  ...Object.fromEntries(held.map((h) => [h, true])),
});

test("a key press has one name", () => {
  assert.equal(keyOf(press(" ")), "Space");
  assert.equal(keyOf(press("F")), "f", "Caps Lock");
  assert.equal(keyOf(press("F", "shiftKey")), "Shift+f");
  assert.equal(keyOf(press("f", "shiftKey")), "Shift+f", "Shift with Caps Lock");
  assert.equal(keyOf(press("?", "shiftKey")), "?");
  assert.equal(keyOf(press("+", "ctrlKey", "shiftKey")), "Ctrl++");
  assert.equal(keyOf(press(" ", "shiftKey", "altKey", "ctrlKey")), "Ctrl+Alt+Shift+Space");
  assert.equal(keyOf(press("Shift", "shiftKey")), null);
  assert.equal(keyOf(press("l", "metaKey")), null);
  assert.equal(keyOf(press("a", "isComposing")), null);
});

test("Shift changes nothing unless it has an action of its own", () => {
  const none = Object.fromEntries(["left", "right", "next_page", "previous_page", "first_page", "last_page", "scroll_down", "scroll_up",
    "fit_both", "fit_height", "fit_original", "enlarge", "spread", "shift_pairs", "direction", "rotate", "image_adjustments", "book_settings", "full_screen", "library"].map((a) => [a, []]));
  const find = finder({ ...none, forward: ["Space"], back: ["Shift+Space"], fit_width: ["w", "Space"] } as unknown as Keys);
  assert.equal(find(press(" ")), "forward");
  assert.equal(find(press(" ", "shiftKey")), "back");
  assert.equal(find(press("W", "shiftKey")), "fit_width");
  assert.equal(find(press("w", "ctrlKey")), undefined);
  assert.equal(find(press("g")), undefined);
});

test("keys are shown as on a keyboard", () => {
  assert.deepEqual(["f", "Shift+ArrowLeft", "Ctrl++", "PageUp", "F11"].map(shown), ["F", "Shift+←", "Ctrl++", "Page Up", "F11"]);
});
