import { get, type RecentBook, type Totals } from "../api.ts";
import { el } from "../dom.ts";
import { locale, t } from "../i18n.ts";
import { dateTime, duration, monthStarts } from "./format.ts";

interface Recent { books: RecentBook[]; first_session: number | null }

function place({ page, pages, finished }: RecentBook) {
  if (!pages) return t("Page {page}", { page: page + 1 });
  return finished && page + 1 >= pages ? t("Finished") : t("Page {page} of {pages}", { page: page + 1, pages });
}

function recentBooks(books: RecentBook[]) {
  return el("section", {}, el("h2", {}, t("Recently read")),
    el("ol", { className: "recent" }, ...books.map((b) => el("li", {}, el("a", { href: `#/read/${b.id}` },
      el("span", { className: "name" }, b.title),
      el("span", { className: "quiet" }, `${place(b)}, ${dateTime(b.read_at)}`))))));
}

function monthTable(starts: number[], totals: Totals[]) {
  const longest = Math.max(...totals.map((t) => t.active_ms));
  const rows = totals.map((t, i) => {
    const bar = el("div", { className: "month-bar" });
    bar.style.width = `${(100 * t.active_ms) / (longest || 1)}%`;
    const name = new Date(starts[i]!).toLocaleDateString(locale, { year: "numeric", month: "long" });
    return el("tr", {}, el("th", { scope: "row" }, name), el("td", { className: "time" }, duration(t.active_ms), bar),
      el("td", {}, t.pages_read.toLocaleString()), el("td", {}, t.books_finished.toLocaleString()));
  });
  const head = [t("Month"), t("Time"), t("Pages"), t("Books finished")].map((h) => el("th", { scope: "col" }, h));
  const read = rows.filter((_, i) => totals[i]!.active_ms || totals[i]!.pages_read);
  return el("section", {}, el("h2", {}, t("Per month")),
    el("table", { className: "months" }, el("thead", {}, el("tr", {}, ...head)), el("tbody", {}, ...read.reverse())));
}

export function historyScreen(root: HTMLElement): () => void {
  const ended = new AbortController(), { signal } = ended;
  const screen = el("div", { className: "history" },
    el("header", {}, el("a", { href: "#/" }, t("Library")), el("h1", {}, t("Reading history"))));
  root.append(screen);
  addEventListener("keydown", (e) => { if (e.key === "Escape") location.hash = "#/"; }, { signal });

  const load = async () => {
    const { books, first_session } = await get<Recent>("/history", signal);
    if (first_session === null) return void screen.append(el("p", {}, t("No book was read yet.")));
    const starts = monthStarts(first_session, Date.now());
    const totals = await get<Totals[]>(`/history/totals?starts=${starts}`, signal);
    screen.append(el("div", { className: "columns" }, recentBooks(books), monthTable(starts, totals)));
  };
  load().catch((e: Error) => { if (!signal.aborted) screen.append(el("p", { className: "error" }, e.message)); });
  return () => ended.abort();
}
