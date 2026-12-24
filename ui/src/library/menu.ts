import type { Book } from "./rows.ts";

export interface MenuItem {
  label: string;
  /** The list is loaded again when it ends. A failure is shown. */
  run(book: Book): Promise<void>;
}

/** One line per feature. While it is empty, books have no menu button and no right-click menu. */
export const menu: MenuItem[] = [
];
