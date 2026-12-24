import { el } from "./dom.ts";
import { readerScreen } from "./reader/reader.ts";

/** Fills the root element and returns a function that ends the screen. */
export type Screen = (root: HTMLElement, id: number) => () => void;

const screens: [RegExp, Screen][] = [
  [/^#\/read\/(\d+)$/, readerScreen],
  [/^/, (root) => { root.append(el("p", { className: "notice" }, "Start comieye with a book.")); return () => {}; }],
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
