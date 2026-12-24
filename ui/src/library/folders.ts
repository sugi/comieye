import { number } from "../i18n.ts";
import { get } from "../api.ts";
import { el } from "../dom.ts";
import type { Folder } from "./rows.ts";
import { TOP, Virtual, type Position } from "./virtual.ts";

interface Subfolder extends Folder { name: string; books: number }
interface Entry { label: string; count: string; to: Folder | null }

const contains = (outer: Folder | null, inner: Folder) =>
  outer?.root === inner.root && (!outer.path || `${inner.path}/`.startsWith(`${outer.path}/`));

/** The folders inside the current one, and the way back up. */
export class Folders {
  #entries: Entry[] = [];
  #list: Virtual<Entry>;
  #request = new AbortController();
  /** The folder whose contents are shown. `undefined` until the first ones have arrived. */
  #at: Folder | null | undefined;

  constructor(open: (to: Folder | null) => void) {
    this.#list = new Virtual<Entry>({
      shape: () => ({ columns: 1, height: 32 }),
      get: (i) => this.#entries[i],
      make: (f) => {
        const b = el("button", { type: "button", title: f!.label }, el("span", {}, f!.label), el("small", {}, f!.count));
        b.addEventListener("click", () => open(f!.to));
        return b;
      },
    });
    this.#list.element.tabIndex = -1;
  }

  get element() {
    return this.#list.element;
  }

  start() {
    this.#list.start(0);
  }

  get position() {
    return this.#list.position;
  }

  /** `up` leads to the folder above, if there is one. `position` is used the first time. */
  async load(at: Folder | null, up: { label: string; to: Folder | null } | null, position: Position) {
    this.#request.abort();
    const { signal } = (this.#request = new AbortController());
    const q = at ? `?${new URLSearchParams({ root: String(at.root), path: at.path })}` : "";
    const found = await get<Subfolder[]>(`/library/folders${q}`, signal).catch((e) => { if (!signal.aborted) throw e; });
    if (!found) return;
    this.#entries = found.map((f) => ({ label: f.name, count: number(f.books), to: { root: f.root, path: f.path } }));
    if (up) this.#entries.unshift({ label: `↑ ${up.label}`, count: "", to: up.to });
    this.element.hidden = !this.#entries.length;
    const before = this.#at, isSame = JSON.stringify(before) === JSON.stringify(at);
    this.#at = at;
    this.#list.set(this.#entries.length, before === undefined ? position : isSame ? this.#list.position : TOP);
    // On the way up, the folder just left stays in view.
    const left = isSame || !before ? -1 : found.findIndex((f) => contains(f, before));
    if (left >= 0) this.#list.reveal(left + (up ? 1 : 0));
  }

  stop() {
    this.#request.abort();
    this.#list.stop();
  }
}
