import { get } from "../api.ts";

export interface Book {
  id: number; title: string; name: string; folder: string; pages: number; size: number;
  added_at: number; last_read_at: number | null; error: string | null;
  /** Version of the thumbnail for its address. */
  thumb: string | null;
}
export type Sort = "name" | "added" | "read" | "size";
/** A folder below a library folder. An empty path is the library folder itself. */
export interface Folder { root: number; path: string }
export interface Query { folder: Folder | null; search: string; sort: Sort; descending: boolean }

interface Answer { total: number; offset: number; anchor: number | null; books: Book[] }

/** The server sends no more rows than this at once. */
const MOST = 1000;
const KEEP = 4000;

/**
 * The rows of the list around the part in view. One request runs at a time, always for what is in view at that moment,
 * so scrolling fast skips the parts in between.
 */
export class Rows {
  query: Query = { folder: null, search: "", sort: "name", descending: false };
  /** `null` until the first answer. */
  total: number | null = null;
  /** `moved` tells how many places the rows in view have moved. A new list starts at its beginning. */
  changed: (moved: number, isNew: boolean) => void = () => {};
  failed: (e: Error) => void = () => {};

  #rows = new Map<number, Book>();
  #first = 0;
  #end = 0;
  #anchored = false;
  #outdated: "no" | "same list" | "new list" = "new list";
  #request: AbortController | null = null;

  get(index: number) {
    return this.#rows.get(index);
  }

  indexOf(id: number) {
    for (const [i, b] of this.#rows) if (b.id === id) return i;
    return null;
  }

  /** Whether a book in view may still get a thumbnail. */
  isWaitingForThumbs() {
    for (let i = this.#first; i < this.#end; i++) if (this.#rows.get(i)?.thumb === null && !this.#rows.get(i)!.error) return true;
    return false;
  }

  show(query: Partial<Query>) {
    Object.assign(this.query, query);
    this.#outdated = "new list";
    this.stop();
    this.load();
  }

  /** Loads the rows in view again and keeps them in place. */
  refresh() {
    if (this.#outdated === "no") this.#outdated = "same list";
    this.load();
  }

  /** `anchored` keeps the first row in view where it is when books are added before it. */
  view(first: number, end: number, anchored: boolean) {
    [this.#first, this.#end, this.#anchored] = [first, end, anchored];
    this.load();
  }

  stop() {
    this.#request?.abort();
    this.#request = null;
  }

  #isMissing(first: number, end: number) {
    for (let i = Math.max(first, 0); i < Math.min(end, this.total ?? 0); i++) if (!this.#rows.has(i)) return true;
    return false;
  }

  /** Loads what is in view, unless it is there already. */
  load() {
    const inView = this.#end - this.#first;
    if (this.#request || !inView) return;
    const outdated = this.#outdated, first = outdated === "new list" ? 0 : this.#first;
    const around = Math.min(inView, Math.floor((MOST - inView) / 2)), near = Math.floor(around / 2);
    if (outdated === "no" && !this.#isMissing(first - near, first + inView + near)) return;

    const { folder, search, sort, descending } = this.query, offset = Math.max(first - around, 0);
    const q = new URLSearchParams({ search, sort, descending: String(descending), offset: String(offset),
      limit: String(first + inView + around - offset) });
    if (folder) { q.set("root", String(folder.root)); q.set("path", folder.path); }
    const anchor = outdated === "same list" && this.#anchored ? this.#rows.get(first) : undefined;
    if (anchor) { q.set("anchor", String(anchor.id)); q.set("at", String(first)); }

    const request = (this.#request = new AbortController());
    get<Answer>(`/library/books?${q}`, request.signal).then((a) => {
      if (request.signal.aborted) return;
      this.#request = null;
      if (this.#outdated === outdated) this.#outdated = "no";
      this.#store(a, outdated !== "no");
      this.changed(anchor && a.anchor !== null ? a.anchor - first : 0, outdated === "new list");
      this.load();
    }, (e: Error) => {
      if (request.signal.aborted) return;
      this.#request = null;
      this.failed(e);
    });
  }

  #store(a: Answer, replace: boolean) {
    // A row that is the same as before stays the same object, so that its tile is not drawn again.
    const known = new Map([...this.#rows.values()].map((b) => [b.id, b]));
    if (replace || this.#rows.size > KEEP) this.#rows.clear();
    this.total = a.total;
    a.books.forEach((b, i) => {
      const old = known.get(b.id);
      this.#rows.set(a.offset + i, old && JSON.stringify(old) === JSON.stringify(b) ? old : b);
    });
  }
}
