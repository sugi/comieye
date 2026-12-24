import { el } from "../dom.ts";
import { answer, counted, locale, t } from "../i18n.ts";
import type { Book, Sort } from "./rows.ts";

const PADDING = 8, TEXT = 66, WIDTH = 190;

/** Covers have the shape 7:10, close to most comics. At least three side by side, also on phones. */
export function shape(width: number) {
  const columns = Math.max(3, Math.floor(width / WIDTH));
  return { columns, height: Math.floor((width / columns - 2 * PADDING) * 10 / 7) + TEXT + 2 * PADDING };
}

const date = (t: number) => new Date(t).toLocaleDateString(locale);
const megabytes = (n: number) => `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)} MB`;

/** The value that the list is sorted by, or else the folder. */
export const details: Record<Sort, (b: Book) => string> = {
  name: (b) => b.folder.split("/").at(-1)!,
  added: (b) => date(b.added_at),
  read: (b) => (b.last_read_at ? date(b.last_read_at) : t("Not read yet")),
  size: (b) => megabytes(b.size),
};

export function tile(b: Book | undefined) {
  if (!b) return el("div", { className: "tile" }, el("div", { className: "cover" }));
  const cover = el("div", { className: "cover" });
  if (b.error) cover.append(el("strong", {}, t("Cannot be read")), el("span", {}, answer(b.error)));
  else if (b.thumb) cover.append(el("img", { src: `/api/books/${b.id}/thumb?v=${b.thumb}`, alt: "", decoding: "async", draggable: false }));
  const link = el("a", { tabIndex: -1, draggable: false }, cover,
    el("span", { className: "title" }, b.title), el("span", { className: "detail" }));
  // A click on a book that cannot be read shows why, and opens it only when asked again.
  if (!b.error) link.href = `#/read/${b.id}`;
  return el("div", { className: "tile", id: `book-${b.id}`, role: "option",
    title: `${b.folder && `${b.folder}/`}${b.name}\n${counted(b.pages, "{n} page", "{n} pages")}, ${megabytes(b.size)}` }, link,
    el("button", { type: "button", className: "more", tabIndex: -1, title: t("Menu"), ariaLabel: t("Menu of {name}", { name: b.title }) }, "⋯"));
}
