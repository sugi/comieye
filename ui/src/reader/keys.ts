import { t } from "../i18n.ts";

/** What a key can do, named as in the settings file, in the order of the settings screen. */
export const ACTIONS = {
  forward: t("Next part of the page, then the next page"),
  back: t("Previous part of the page, then the previous page"),
  left: t("Turn to the left"),
  right: t("Turn to the right"),
  next_page: t("Next page"),
  previous_page: t("Previous page"),
  first_page: t("First page"),
  last_page: t("Last page"),
  scroll_down: t("Scroll down"),
  scroll_up: t("Scroll up"),
  fit_both: t("Whole page"),
  fit_width: t("Fit width"),
  fit_height: t("Fit height"),
  fit_original: t("Original size"),
  enlarge: t("Enlarge"),
  spread: t("Spread"),
  shift_pairs: t("Shift the pairs"),
  direction: t("Reading direction"),
  rotate: t("Rotate the page"),
  image_adjustments: t("Image adjustments"),
  book_settings: t("Book settings"),
  full_screen: t("Full screen"),
  library: t("End full screen, then back to the library"),
};
export type Action = keyof typeof ACTIONS;
export type Keys = Record<Action, string[]>;

type Press = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "isComposing">;

const NOT_ALONE = /^(Control|Shift|Alt|AltGraph|Meta|CapsLock|NumLock|ScrollLock|Fn|FnLock|Process|Dead|Unidentified)$/;

/** The name of a key press in the settings file. `null` for a modifier on its own, or while an input method is at work. */
export function keyOf({ key, ctrlKey, altKey, shiftKey, metaKey, isComposing }: Press): string | null {
  if (metaKey || isComposing || NOT_ALONE.test(key)) return null;
  const isCharacter = key.length === 1 && key !== " ";
  // Caps Lock changes letters. For a symbol such as "?", Shift is already part of the character.
  const lower = isCharacter ? key.toLowerCase() : key;
  const shift = shiftKey && !(isCharacter && lower === key.toUpperCase());
  return `${ctrlKey ? "Ctrl+" : ""}${altKey ? "Alt+" : ""}${shift ? "Shift+" : ""}${key === " " ? "Space" : lower}`;
}

/** Finds the action of a key press. A key without an action of its own for Shift does the same with it. */
export function finder(keys: Keys): (e: Press) => Action | undefined {
  const all = new Map<string, Action>();
  for (const a of Object.keys(ACTIONS) as Action[]) for (const k of keys[a]) if (!all.has(k)) all.set(k, a);
  return (e) => {
    const key = keyOf(e);
    return key === null ? undefined : all.get(key) ?? all.get(key.replace(/Shift\+(?=.)/, ""));
  };
}

const SHOWN: Record<string, string> = {
  ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Escape: "Esc", PageUp: "Page Up", PageDown: "Page Down",
};

/** How people know the key. */
export function shown(key: string): string {
  const [, modifiers, name] = key.match(/^((?:Ctrl\+|Alt\+|Shift\+)*)(.+)$/)!;
  return modifiers + (SHOWN[name!] ?? (name!.length === 1 ? name!.toUpperCase() : name!));
}
