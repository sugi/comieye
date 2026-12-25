import { get, send, type BookSettings } from "../api.ts";
import { el } from "../dom.ts";
import { choose as chooseLanguage, chosen, LANGUAGES, t, type Language } from "../i18n.ts";
import { CONTROLS } from "../reader/adjust-panel.ts";
import { ROWS } from "../reader/book-settings.ts";
import type { Keys } from "../reader/keys.ts";
import { keyRows } from "./keys.ts";

interface Settings extends Omit<BookSettings, "view"> {
  view: Omit<BookSettings["view"], "shift">;
  library: { roots: string[]; allow_delete_from_web: boolean };
  web: { address: string; hosts: string[]; idle_exit_minutes: number };
  keys: Keys;
  commands: { name: string; run: string[] }[];
}
interface InFile { file: string; settings: Settings; defaults: Settings }

/** Only in the desktop window. */
declare global { interface Window { comieyeWindow?: { chooseFolders(title: string): Promise<string[]> } } }

/** Time without a further change of a slider before it is stored, in ms. */
const PAUSE = 200;

interface Control { element: HTMLElement; input: HTMLElement; show(value: unknown): void }
type Kind = (changed: (value: unknown, pause?: number) => void) => Control;
interface Row { key: string; label: string; hint?: string; kind: Kind }

const onOff: Kind = (changed) => {
  const input = el("input", { type: "checkbox" });
  input.addEventListener("change", () => changed(input.checked));
  return { element: input, input, show: (v) => { input.checked = v as boolean; } };
};

const slider = ([low, high, step]: [number, number, number]): Kind => (changed) => {
  const input = el("input", { type: "range" }), output = el("output");
  const text = (v: number) => { output.textContent = String(+v.toFixed(2)); };
  input.addEventListener("input", () => { text(input.valueAsNumber); changed(input.valueAsNumber, PAUSE); });
  return {
    element: el("div", { className: "slider" }, input, output), input,
    show(v) {
      const now = v as number;
      // The file may hold a value outside the usual range.
      Object.assign(input, { min: Math.min(low, now), max: Math.max(high, now), step, value: now });
      text(now);
    },
  };
};

const choice = (options: [string | boolean, string][]): Kind => (changed) => {
  const input = el("select", {}, ...options.map(([v, text]) => el("option", { value: String(v) }, text)));
  input.addEventListener("change", () => changed(input.value));
  return { element: input, input, show: (v) => { input.value = String(v); } };
};

/** `read` returns `undefined` for text that is not stored. */
const field = (type: "text" | "number", read: (i: HTMLInputElement) => unknown, limits = {}): Kind => (changed) => {
  const input = el("input", { type, spellcheck: false, autocomplete: "off", ...limits });
  let shown = "";
  input.addEventListener("change", () => {
    if (!input.reportValidity()) return;
    const value = read(input);
    if (value === undefined) input.value = shown;
    else changed(value);
  });
  input.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || input.value === shown) return;
    input.value = shown;
    e.stopPropagation();
  });
  return { element: input, input, show: (v) => { shown = input.value = Array.isArray(v) ? v.join(", ") : String(v); } };
};
const number = (min: number, max: number) =>
  field("number", (i) => (Number.isNaN(i.valueAsNumber) ? undefined : i.valueAsNumber), { min, max, step: 1 });

const fromBook = (key: string, hint?: string): Row => {
  const { label, options } = ROWS[key]!;
  return { key, label, kind: typeof options[0]![0] === "boolean" ? onOff : choice(options), ...(hint && { hint }) };
};

const SECTIONS: { title: string; text?: string; rows: Row[] }[] = [
  {
    title: t("Reading"), text: t("For all books that have no value of their own. “Book settings” in the reader sets one book."), rows: [
      fromBook("view.fit"), fromBook("view.allow_upscale", t("Make small pages as large as the window")), fromBook("view.spread"),
      fromBook("view.direction"), fromBook("reading.open_at"),
      { key: "reading.pages_per_second", label: t("Speed of a held key"), hint: t("Pages per second"), kind: number(1, 1000) },
      { key: "reading.prepared_mb", label: t("Memory for prepared pages"), hint: t("In MiB"), kind: number(16, 16384) },
    ],
  },
  {
    title: t("Image adjustments"), text: t("For all books that have no value of their own. The same button in the reader sets one book and shows the result."),
    rows: CONTROLS.map(([name, label, range]) => ({ key: `enhance.${name}`, label, kind: range ? slider(range) : onOff })),
  },
  {
    title: t("Web access"), text: t("For “comieye serve”. Changes apply when it starts the next time."), rows: [
      {
        key: "web.address", label: t("Address and port"), kind: field("text", (i) => i.value.trim() || undefined),
        hint: t("127.0.0.1:8424 is only for this computer. 0.0.0.0:8424 lets other devices connect, and needs a password. The connection is not encrypted"),
      },
      {
        key: "web.hosts", label: t("Names of this computer"), hint: t("Such as comics.example.org. Separate several with commas"),
        kind: field("text", (i) => i.value.split(",").map((h) => h.trim()).filter(Boolean)),
      },
      { key: "web.idle_exit_minutes", label: t("Stop when unused"), hint: t("After this many minutes"), kind: number(1, 1440) },
      { key: "library.allow_delete_from_web", label: t("Trash from a browser"), hint: t("Browsers may move books to the trash"), kind: onOff },
    ],
  },
];

const valueIn = (s: Settings, key: string) => {
  const [section, name] = key.split(".") as [string, string];
  return (s as unknown as Record<string, Record<string, unknown>>)[section]![name];
};
const isSame = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

export function settingsScreen(root: HTMLElement): () => void {
  const ended = new AbortController(), { signal } = ended;
  /** Changes without an answer yet. `undefined` goes back to the default. */
  const waiting = new Map<string, unknown>();
  let now: InFile, timer = 0, notes = "", saving = Promise.resolve();
  /** The value on screen. The next change of a list starts from it, not from the last answer. */
  const current = (key: string) =>
    waiting.has(key) ? waiting.get(key) ?? valueIn(now.defaults, key) : valueIn(now.settings, key);

  const state = el("output", { className: "quiet" });
  const body = el("div", {});
  const screen = el("div", { className: "settings" },
    el("header", {}, el("a", { href: "#/" }, t("Library")), el("h1", {}, t("Settings")), state), body);
  root.append(screen);
  addEventListener("keydown", (e) => { if (e.key === "Escape") location.hash = "#/"; }, { signal });

  const tell = (text: string, isError = false) => {
    state.textContent = text;
    state.className = isError ? "error" : "quiet";
  };

  function change(key: string, value: unknown, pause = 0) {
    waiting.set(key, value);
    clearTimeout(timer);
    timer = window.setTimeout(() => { saving = saving.then(save); }, pause);
    show();
  }

  async function save() {
    const values = [...waiting];
    const note = notes;
    notes = "";
    let problem = "";
    for (const [key, value] of values) {
      try {
        now = value === undefined ? await send("DELETE", `/settings/${key}`) : await send("PUT", `/settings/${key}`, value);
      } catch (e) {
        problem = (e as Error).message;
      }
      if (waiting.get(key) === value) waiting.delete(key);
    }
    if (signal.aborted || !values.length) return;
    tell(problem ? t("Not saved: {why}", { why: problem }) : note ? t("Saved. {note}", { note }) : t("Saved"), !!problem);
    show();
  }

  const rows = SECTIONS.flatMap((s) => s.rows).map(({ key, label, hint, kind }) => {
    const control = kind((value, pause) => change(key, value, pause)), id = `set-${key.replace(".", "-")}`;
    control.input.id = id;
    const reset = el("button", { type: "button", ariaLabel: t("Reset {name}", { name: label }), title: t("Back to the default") }, "\u21ba");
    reset.addEventListener("click", () => change(key, undefined));
    const name = el("div", {}, el("label", { htmlFor: id }, label));
    if (hint) {
      name.append(el("p", { className: "quiet", id: `${id}-hint` }, hint));
      control.input.setAttribute("aria-describedby", `${id}-hint`);
    }
    const show = () => {
      if (waiting.has(key)) return;
      const value = valueIn(now.settings, key);
      control.show(value);
      // Hidden, but it keeps its place.
      reset.style.visibility = isSame(value, valueIn(now.defaults, key)) ? "hidden" : "";
    };
    return { key, show, element: el("div", { className: "row" }, name, control.element, reset) };
  });

  const keys = keyRows({
    keys: () => Object.fromEntries(Object.keys(now.settings.keys).map((a) => [a, current(`keys.${a}`)])) as Keys,
    defaults: () => now.defaults.keys,
    change: (action, list) => change(`keys.${action}`, list),
    note: (text) => { notes = `${notes} ${text}`.trim(); },
  });

  const folders = el("ul", { className: "roots" });
  const roots = () => current("library.roots") as string[];
  const setFolders = (list: string[]) => change("library.roots", list);
  const add = (more: string[]) => {
    const fresh = more.filter((f) => f && !roots().includes(f));
    if (fresh.length) setFolders([...roots(), ...fresh]);
  };
  const path = el("input", { type: "text", placeholder: "/path/to/books", ariaLabel: t("Path of a folder"), spellcheck: false, autocomplete: "off" });
  const form = el("form", { className: "add" }, path, el("button", {}, t("Add")));
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    // Cleared once it is stored, so that a mistake can be corrected.
    add([path.value.trim().replace(/(.)\/+$/, "$1")]);
  });
  const { comieyeWindow } = window;
  if (comieyeWindow) {
    const choose = el("button", { type: "button" }, t("Choose folder…"));
    choose.addEventListener("click", () => { comieyeWindow.chooseFolders(t("Folders with books")).then(add, (e: Error) => tell(e.message, true)); });
    form.append(choose);
  }

  function show() {
    for (const r of rows) r.show();
    keys.show();
    folders.replaceChildren(...roots().map((f) => {
      const remove = el("button", { type: "button", ariaLabel: t("Remove {name}", { name: f }) }, t("Remove"));
      remove.addEventListener("click", () => setFolders(roots().filter((r) => r !== f)));
      return el("li", {}, el("span", {}, f), remove);
    }));
    if (now.settings.library.roots.includes(path.value.trim().replace(/(.)\/+$/, "$1"))) path.value = "";
  }

  const languages: [Language | "", string][] = [["", t("Same as the system")], ["en", "English"],
    ...Object.entries(LANGUAGES).map(([l, { name }]) => [l as Language, name] as [Language, string])];
  const language = el("select", { id: "set-language" }, ...languages.map(([v, text]) => el("option", { value: v }, text)));
  language.value = chosen ?? "";
  language.addEventListener("change", () => {
    chooseLanguage((language.value || null) as Language | null);
    clearTimeout(timer);
    if (waiting.size) saving = saving.then(save);
    void saving.then(() => location.reload());
  });

  function build() {
    const { commands } = now.settings;
    const text = (t: string) => el("p", { className: "quiet" }, t);
    body.append(
      el("section", {}, el("h2", {}, t("Library folders")),
        text(t("Removing a folder only takes its books off the list. The files stay, and so does the history.")), folders, form),
      el("section", {}, el("h2", {}, t("Language")), text(t("For this window only. Browsers follow their own language.")),
        el("div", { className: "row" }, el("label", { htmlFor: language.id }, t("Language")), language)),
      ...SECTIONS.map((s) => el("section", {}, el("h2", {}, s.title), ...(s.text ? [text(s.text)] : []),
        ...rows.filter((r) => s.rows.some((x) => x.key === r.key)).map((r) => r.element))),
      el("section", {}, el("h2", {}, t("Keys in the reader")),
        text(t("Press + and then the new key, also together with Ctrl, Alt or Shift. A click elsewhere cancels.")), ...keys.elements),
      el("section", {}, el("h2", {}, t("Commands in the menu of a book")),
        ...(commands.length ? [el("ul", {}, ...commands.map((c) => el("li", {}, `${c.name}: `, el("code", {}, c.run.join(" ")))))] : []),
        text(t("For safety, commands can only be changed in the settings file:")), el("p", {}, el("code", {}, now.file))));
  }

  get<InFile>("/settings", signal).then((s) => { now = s; build(); show(); },
    (e: Error) => { if (!signal.aborted) body.append(el("p", { className: "error" }, e.message)); });
  return () => {
    ended.abort();
    clearTimeout(timer);
    if (waiting.size) saving = saving.then(save);
  };
}
