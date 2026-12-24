import { el } from "../dom.ts";

export function libraryScreen(root: HTMLElement): () => void {
  root.append(el("p", { className: "notice" }, "Start comieye with a book."));
  return () => {};
}
