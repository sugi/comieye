import { historyScreen } from "./history/history.ts";
import { libraryScreen } from "./library/library.ts";
import { readerScreen } from "./reader/reader.ts";
import { settingsScreen } from "./settings/settings.ts";

/** Fills the root element and returns a function that ends the screen. `id` is the number in the address, if any. */
export type Screen = (root: HTMLElement, id: number) => () => void;

const screens: [RegExp, Screen][] = [
  [/^#\/read\/(\d+)$/, readerScreen],
  [/^#\/history$/, historyScreen],
  [/^#\/settings$/, settingsScreen],
  [/^/, libraryScreen],
];

const root = document.querySelector<HTMLElement>("#app")!;
let leave = () => {};

function show() {
  leave();
  root.replaceChildren();
  for (const [pattern, screen] of screens) {
    const m = location.hash.match(pattern);
    if (!m) continue;
    leave = screen(root, Number(m[1]));
    return;
  }
}

addEventListener("hashchange", show);
show();
