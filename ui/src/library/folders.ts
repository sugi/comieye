import { get } from "../api.ts";
import { el } from "../dom.ts";
import type { Folder } from "./rows.ts";
import { Virtual } from "./virtual.ts";

interface Subfolder extends Folder { name: string; books: number }
interface Entry { label: string; count: string; to: Folder | null }

/** The folders inside the current one, and the way back up. */
export class Folders {
  #entries: Entry[] = [];
  #list: Virtual<Entry>;
  #request = new AbortController();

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
    this.#list.start(this.#entries.length);
  }

  /** `up` leads to the folder above, if there is one. */
  async load(at: Folder | null, up: { label: string; to: Folder | null } | null) {
    this.#request.abort();
    const { signal } = (this.#request = new AbortController());
    const q = at ? `?${new URLSearchParams({ root: String(at.root), path: at.path })}` : "";
    const found = await get<Subfolder[]>(`/library/folders${q}`, signal).catch((e) => { if (!signal.aborted) throw e; });
    if (!found) return;
    this.#entries = found.map((f) => ({ label: f.name, count: f.books.toLocaleString("en"), to: { root: f.root, path: f.path } }));
    if (up) this.#entries.unshift({ label: `↑ ${up.label}`, count: "", to: up.to });
    this.element.hidden = !this.#entries.length;
    this.#list.set(this.#entries.length);
  }

  stop() {
    this.#request.abort();
    this.#list.stop();
  }
}
