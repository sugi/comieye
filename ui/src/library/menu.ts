import { get, send } from "../api.ts";
import { counted, t } from "../i18n.ts";
import { message } from "./popups.ts";
import type { Book } from "./rows.ts";

export interface MenuItem {
  label: string;
  /** The list is loaded again when it ends. A failure is shown. */
  run(book: Book): Promise<void>;
}

interface Actions { trash: boolean; open_with: boolean; commands: string[] }
interface Contents { folder: boolean; link: boolean; books: number; files: number }

/** What this window may do. While it is empty, books have no menu button and no right-click menu. */
export let menu: MenuItem[] = [];

export async function loadMenu(signal: AbortSignal) {
  const { trash, open_with, commands } = await get<Actions>("/actions", signal);
  menu = commands.map((label, number) => ({ label, run: (b) => send("POST", `/books/${b.id}/commands/${number}`) }));
  if (open_with) menu.unshift({ label: t("Open with…"), run: (b) => send("POST", `/books/${b.id}/open-with`, { title: t("Open with…"), other: t("Other…") }) });
  if (trash) menu.push({ label: t("Move to trash…"), run: moveToTrash });
}

async function moveToTrash({ id, name }: Book) {
  const { folder, link, books, files } = await get<Contents>(`/books/${id}/trash`);
  const what: string[] = [];
  if (link) {
    what.push(t("This is a link. Only the link is moved, and what it leads to stays."));
    if (books) what.push(counted(books, "The library also loses another book found through it.", "The library also loses {n} other books found through it."));
  } else if (folder) {
    what.push(books ? counted(books, "The whole folder is moved, with another book inside it.", "The whole folder is moved, with {n} other books inside it.")
      : t("The whole folder is moved."));
  } else if (files > 1) what.push(t("All {n} files of this book are moved.", { n: files }));
  what.push(t("The reading history is kept."));
  if (await message(t("Move “{name}” to the trash?", { name }), what.join(" "), t("Move to trash"), t("Cancel"))) {
    await send("POST", `/books/${id}/trash`);
  }
}
