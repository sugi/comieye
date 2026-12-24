import { el } from "../dom.ts";

export function historyScreen(root: HTMLElement): () => void {
  root.append(el("p", { className: "notice" }, "No history yet."));
  return () => {};
}
