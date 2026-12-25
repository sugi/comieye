import { get, send } from "../api.ts";
import { el } from "../dom.ts";
import { answer, counted, number, t, type Text } from "../i18n.ts";
import { Folders } from "./folders.ts";
import { loadMenu, menu } from "./menu.ts";
import { orderIn, storeOrder } from "./order.ts";
import { message, openMenu } from "./popups.ts";
import { Rows, type Book, type Folder, type Sort } from "./rows.ts";
import { details, shape, tile } from "./tile.ts";
import { TOP, Virtual } from "./virtual.ts";

interface About { settings: string; can_change_settings: boolean; login: boolean; roots: { id: number; name: string }[] }
interface Job { running: boolean; done: number; total: number; changes: number; error: string | null }
interface Jobs extends Job { thumbs: Job; unreadable: string[]; skipped: number }

const SORTS: [string, Sort, boolean][] = [
  [t("Name, A to Z"), "name", false], [t("Name, Z to A"), "name", true],
  [t("Added, newest first"), "added", true], [t("Added, oldest first"), "added", false],
  [t("Read, newest first"), "read", true], [t("Read, oldest first"), "read", false],
  [t("Size, largest first"), "size", true], [t("Size, smallest first"), "size", false],
];
const POLL_MS = { busy: 1000, idle: 3000 };
/** Nothing is asked for when nobody has been here for this long. Otherwise a forgotten tab starts `comieye serve` again and again. */
const UNATTENDED_MS = 5 * 60_000;

/** Stays while a book is read, so that the reader leads back to the same place. */
const kept = { rows: new Rows(), position: TOP, folders: TOP, selected: null as { index: number; id: number | undefined } | null };
Object.assign(kept.rows.query, orderIn(document.cookie));

class Library {
  #rows = kept.rows;
  #about: About = { settings: "", can_change_settings: false, login: false, roots: [] };
  #jobs: Jobs | null = null;
  #ended = new AbortController();
  #timer = 0;
  #usedAt = Date.now();
  #paused = false;

  #root: HTMLElement;
  /** Only shown where the folders have no room beside the books. */
  #toggle = el("button", { type: "button", className: "narrow" }, t("Folders"));
  #crumbs = el("nav", {}, t("Library"));
  #search = el("input", { type: "search", placeholder: t("Search (/)"), ariaLabel: t("Search"), spellcheck: false, autocomplete: "off" });
  #sort = el("select", { ariaLabel: t("Order") }, ...SORTS.map(([label], i) => el("option", { value: String(i) }, label)));
  #count = el("output", { className: "count" });
  #state = el("output", { className: "state" });
  /** What the last scan could not read. */
  #leftOut = el("output", { className: "left-out" });
  #scan = el("button", { type: "button" }, t("Scan now"));
  #logOut = el("button", { type: "button", hidden: true }, t("Log out"));
  #settings = el("a", { className: "button", href: "#/settings", hidden: true }, t("Settings"));
  #notice = el("div", { className: "notice", hidden: true });
  #list: Virtual<Book>;
  #folders = new Folders((to) => this.#open(to));

  constructor(root: HTMLElement) {
    this.#root = root;
    this.#list = new Virtual<Book>({
      shape,
      get: (i) => this.#rows.get(i),
      make: tile,
      update: (e, i) => {
        const b = this.#rows.get(i);
        if (b) e.querySelector(".detail")!.textContent = details[this.#rows.query.sort](b);
        const selected = i === kept.selected?.index;
        e.ariaSelected = String(selected);
        if (selected && b) this.#list.element.setAttribute("aria-activedescendant", e.id);
      },
      viewed: (first, end) => this.#rows.view(first, end, this.#list.element.scrollTop > 0),
    });
    const list = this.#list.element;
    list.role = "listbox";
    list.ariaLabel = t("Books");

    this.#toggle.addEventListener("click", () => root.classList.toggle("folders-open"));
    root.classList.add("library");
    root.append(el("header", {}, this.#toggle, this.#crumbs, this.#search, this.#sort, this.#count, this.#state, this.#scan,
      el("a", { className: "button", href: "#/history" }, t("History")), this.#settings, this.#logOut, this.#leftOut),
      this.#folders.element, el("section", {}, list, this.#notice));

    const { query } = this.#rows, { signal } = this.#ended;
    storeOrder(query);
    this.#search.value = query.search;
    this.#sort.value = String(SORTS.findIndex(([, sort, descending]) => sort === query.sort && descending === query.descending));
    const search = () => { if (this.#search.value !== query.search) this.#rows.show({ search: this.#search.value }); };
    // Text that an input method has not finished is not searched for.
    this.#search.addEventListener("input", (e) => { if (!(e as InputEvent).isComposing) search(); });
    this.#search.addEventListener("compositionend", search);
    this.#sort.addEventListener("change", () => {
      const [, sort, descending] = SORTS[+this.#sort.value]!;
      storeOrder({ sort, descending });
      this.#rows.show({ sort, descending });
      list.focus();
    });
    this.#scan.addEventListener("click", () => {
      send<Jobs>("POST", "/scan").then((j) => this.#follow(j), (e: Error) => this.#fail(e));
    });
    this.#logOut.addEventListener("click", () => {
      send("POST", "/logout").then(() => location.reload(), (e: Error) => this.#fail(e));
    });
    list.addEventListener("click", (e) => this.#click(e));
    list.addEventListener("contextmenu", (e) => {
      // The menu key means the selected book. It has no button.
      const at = this.#indexAt(e) ?? (e.button < 0 ? kept.selected?.index : undefined);
      if (menu.length && at !== undefined) { e.preventDefault(); this.#openMenu(at, e.clientX, e.clientY); }
    });
    addEventListener("keydown", (e) => this.#keyDown(e), { signal });
    document.addEventListener("visibilitychange", () => { if (!document.hidden) this.#used(true); }, { signal });
    for (const type of ["pointerdown", "pointermove", "wheel", "keydown"]) {
      addEventListener(type, () => this.#used(this.#paused), { signal, capture: true, passive: true });
    }

    this.#rows.changed = (moved, isNew) => this.#changed(moved, isNew);
    this.#rows.failed = (e) => this.#fail(e);
    this.#folders.start();
    this.#list.start(this.#rows.total ?? 0, kept.position);
    list.focus();
    this.#showCount();
    this.#showMenu();
    loadMenu(signal).then(() => this.#showMenu(), (e: Error) => { if (!signal.aborted) this.#fail(e); });
    this.#loadFolders();
    // The first answer always differs from what is known, so it loads the list.
    this.#poll();
  }

  close() {
    kept.position = this.#list.position;
    kept.folders = this.#folders.position;
    this.#ended.abort();
    clearTimeout(this.#timer);
    this.#rows.stop();
    this.#folders.stop();
    this.#list.stop();
    this.#root.classList.remove("library", "folders-open", "has-menu");
  }

  // What the list shows

  #open(folder: Folder | null) {
    this.#root.classList.remove("folders-open");
    this.#rows.show({ folder });
    this.#loadFolders();
    this.#list.element.focus();
  }

  #changed(moved: number, isNew: boolean) {
    const at = this.#list.position, s = kept.selected;
    if (isNew) kept.selected = null;
    else if (s) {
      const index = s.id === undefined ? s.index + moved : this.#rows.indexOf(s.id);
      kept.selected = index === null ? null : { index, id: this.#rows.get(index)?.id };
    }
    this.#list.set(this.#rows.total!, isNew ? TOP : { index: at.index + moved, hidden: at.hidden });
    this.#showCount();
  }

  #showMenu() {
    this.#root.classList.toggle("has-menu", menu.length > 0);
  }

  #showCount() {
    const { total, query } = this.#rows, scanning = this.#jobs?.running;
    if (total === null) return;
    this.#count.textContent = counted(total, "{n} book", "{n} books");
    this.#notice.hidden = total > 0;
    if (total > 0) return;
    if (query.search || query.folder) this.#notice.replaceChildren(query.search ? t("No book matches.") : t("No books in this folder."));
    else if (scanning) this.#notice.replaceChildren(t("Looking for books…"));
    else if (this.#about.roots.length) this.#notice.replaceChildren(t("There are no books in the library folders yet."));
    else if (this.#about.can_change_settings) {
      this.#notice.replaceChildren(el("p", {}, t("The library is empty.")),
        el("a", { className: "button", href: "#/settings" }, t("Add your book folders")));
    } else {
      this.#notice.replaceChildren(el("p", {}, t("The library is empty. Add your book folders to this file:")),
        el("p", {}, el("code", {}, this.#about.settings)),
        el("pre", {}, '[library]\nroots = ["/path/to/books"]'),
        el("p", {}, t("Save it, then press “Scan now”.")));
    }
  }

  #loadFolders() {
    get<About>("/library", this.#ended.signal).then((about) => {
      this.#about = about;
      this.#logOut.hidden = !about.login;
      this.#settings.hidden = !about.can_change_settings;
      this.#showCount();
      const { folder } = this.#rows.query, parts = folder?.path.split("/").filter(Boolean) ?? [];
      const way: { label: string; to: Folder | null }[] = [{ label: t("Library"), to: null }];
      // With a single library folder, the whole library is the same as that folder.
      if (folder && about.roots.length > 1) {
        way.push({ label: about.roots.find((r) => r.id === folder.root)?.name ?? "", to: { root: folder.root, path: "" } });
      }
      parts.forEach((label, i) => way.push({ label, to: { root: folder!.root, path: parts.slice(0, i + 1).join("/") } }));
      this.#crumbs.replaceChildren(...way.flatMap(({ label, to }, i): (Node | string)[] => {
        if (i === way.length - 1) return [el("strong", {}, label)];
        const b = el("button", { type: "button" }, label);
        b.addEventListener("click", () => this.#open(to));
        return [b, "›"];
      }));
      return this.#folders.load(folder, way.at(-2) ?? null, kept.folders);
    }).then(() => { this.#toggle.hidden = this.#folders.element.hidden; }).catch((e: Error) => { if (!this.#ended.signal.aborted) this.#fail(e); });
  }

  // Scans and thumbnails

  #used(poll: boolean) {
    this.#usedAt = Date.now();
    if (poll) this.#poll();
  }

  #poll() {
    clearTimeout(this.#timer);
    this.#paused = false;
    if (document.hidden) return;
    get<Jobs>("/scan", this.#ended.signal).then((j) => this.#follow(j), (e: Error) => {
      if (this.#ended.signal.aborted) return;
      this.#fail(e);
      this.#timer = window.setTimeout(() => this.#poll(), POLL_MS.idle);
    });
  }

  #follow(jobs: Jobs) {
    const before = this.#jobs, { thumbs } = jobs;
    this.#jobs = jobs;
    // A scan without changes can still have found a new library folder.
    if (jobs.changes !== before?.changes || (before.running && !jobs.running)) {
      this.#rows.refresh();
      if (before) this.#loadFolders();
    } else if (thumbs.changes !== before.thumbs.changes && this.#rows.isWaitingForThumbs()) this.#rows.refresh();
    // An earlier request may have failed.
    else this.#rows.load();
    const progress = (text: Text, j: Job) => t(text, { done: number(j.done), total: number(j.total) });
    const problem = jobs.error ?? thumbs.error, error = problem && answer(problem);
    this.#state.textContent = jobs.running ? progress(jobs.total ? "Scanning {done} of {total}" : "Scanning…", jobs)
      : thumbs.running && thumbs.total ? progress("Covers {done} of {total}", thumbs) : error ?? "";
    this.#state.title = error ?? "";
    this.#state.classList.toggle("error", !!error && !jobs.running);
    const leftOut = jobs.unreadable.map((folder) => t("The folder {folder} is empty or cannot be read. Is its disk connected?", { folder }));
    if (jobs.skipped) {
      leftOut.push(counted(jobs.skipped, "{n} file or folder was skipped, because its name is not UTF-8.",
        "{n} files or folders were skipped, because their names are not UTF-8."));
    }
    this.#leftOut.textContent = leftOut.join("\n");
    this.#scan.disabled = jobs.running;
    this.#showCount();
    clearTimeout(this.#timer);
    const busy = jobs.running || thumbs.running;
    this.#paused = !busy && Date.now() - this.#usedAt > UNATTENDED_MS;
    if (!this.#paused) this.#timer = window.setTimeout(() => this.#poll(), busy ? POLL_MS.busy : POLL_MS.idle);
  }

  #fail(e: Error) {
    this.#state.textContent = e.message;
    this.#state.title = e.message;
    this.#state.classList.add("error");
  }

  // Choosing a book

  #indexAt(e: Event) {
    const tile = (e.target as Element).closest(".tile[id]");
    return tile ? this.#rows.indexOf(Number(tile.id.slice("book-".length))) ?? undefined : undefined;
  }

  #select(index: number) {
    kept.selected = { index, id: this.#rows.get(index)?.id };
    this.#list.render();
  }

  #moveTo(index: number) {
    this.#select(index);
    this.#list.reveal(index);
  }

  #click(e: MouseEvent) {
    const at = this.#indexAt(e);
    if (at === undefined || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey) return;
    e.preventDefault();
    const more = (e.target as Element).closest(".more")?.getBoundingClientRect();
    if (more) return this.#openMenu(at, more.left, more.bottom);
    this.#select(at);
    this.#read(this.#rows.get(at));
  }

  #read(b: Book | undefined) {
    if (!b) return;
    const open = () => { location.hash = `#/read/${b.id}`; };
    if (b.error) message(b.title, answer(b.error), t("Open anyway")).then((yes) => { if (yes) open(); });
    else open();
  }

  #openMenu(at: number, x: number, y: number) {
    this.#select(at);
    const book = this.#rows.get(at);
    if (!book) return;
    openMenu(menu, x, y, (item) => {
      item.run(book).catch((e: Error) => message(item.label, e.message)).finally(() => this.#rows.refresh());
    });
  }

  #keyDown(e: KeyboardEvent) {
    const target = e.target as HTMLElement;
    if (e.isComposing || e.ctrlKey || e.altKey || e.metaKey || target.closest("dialog, .menu, select")) return;
    if (target === this.#search) {
      if (e.key === "Escape" && !this.#search.value) this.#list.element.focus();
      if (e.key !== "Enter" && e.key !== "ArrowDown") return;
      e.preventDefault();
      this.#list.element.focus();
      if (this.#rows.total) this.#moveTo(this.#list.position.index);
      return;
    }
    if (e.key === "/") {
      e.preventDefault();
      this.#search.focus();
      this.#search.select();
      return;
    }
    // Enter presses the button that has the focus.
    if (target.closest("button, a")) return;
    const { columns, position } = this.#list, s = kept.selected, last = (this.#rows.total ?? 0) - 1;
    if (e.key === "Enter") {
      // Otherwise the same key press would also press the button of a message.
      e.preventDefault();
      if (s) this.#read(this.#rows.get(s.index));
      return;
    }
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns }[e.key];
    if (!step || last < 0) return;
    e.preventDefault();
    if (!s || !this.#list.isInView(s.index)) return this.#moveTo(Math.min(position.index, last));
    const to = s.index + step;
    // Down from the last full row goes to the end of the row below it.
    if (to > last && Math.floor(s.index / columns) < Math.floor(last / columns)) this.#moveTo(last);
    else if (to >= 0 && to <= last) this.#moveTo(to);
  }
}

export function libraryScreen(root: HTMLElement): () => void {
  const library = new Library(root);
  return () => library.close();
}
