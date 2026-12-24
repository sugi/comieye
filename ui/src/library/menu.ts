import { get, send } from "../api.ts";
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
  if (open_with) menu.unshift({ label: "Open with…", run: (b) => send("POST", `/books/${b.id}/open-with`) });
  if (trash) menu.push({ label: "Move to trash…", run: moveToTrash });
}

async function moveToTrash({ id, name }: Book) {
  const { folder, link, books, files } = await get<Contents>(`/books/${id}/trash`);
  const others = books === 1 ? "another book" : `${books.toLocaleString("en")} other books`;
  const what = link ? `This is a link. Only the link is moved, and what it leads to stays. ${books ? `The library also loses ${others} found through it. ` : ""}`
    : folder ? `The whole folder is moved${books ? `, with ${others} inside it` : ""}. `
    : files > 1 ? `All ${files} files of this book are moved. ` : "";
  if (await message(`Move “${name}” to the trash?`, `${what}The reading history is kept.`, "Move to trash", "Cancel")) {
    await send("POST", `/books/${id}/trash`);
  }
}
