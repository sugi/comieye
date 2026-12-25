// A library of generated rows, written into the database without a scan. The files need not exist.
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

const PLACES = ["北の", "海辺の", "真夜中の", "Silver ", "夏の", "Lost ", "鏡の", "はるかな"];
const THINGS = ["探偵", "ｶﾞｰﾃﾞﾝ", "図書館", "Railway", "料理人", "猫", "Knights", "放課後", "時計塔", "ドラゴン"];
const PEOPLE = ["佐藤一", "Mori Ken", "鈴木花", "高橋葉", "J. Smith", "田中海", "Ａ．Ｋｉｍ"];
const TAGS = ["SF", "日常", "mystery", "歴史", "スポーツ"];

const pick = <T>(from: T[], n: number) => from[n % from.length]!;
const normalize = (s: string) => s.normalize("NFKC").toLowerCase().normalize("NFKC");
/** The same as `sort_key` of the core for numbers of up to 9 digits. */
export const sortKey = (s: string) => normalize(s).replace(/[0-9]+/g, (d) => { const n = d.replace(/^0+/, ""); return n.length + n; });

export interface Row { id: number; folder: string; name: string }

/** Row `i` of the generated library: 20 volumes per series, 5 series per author. */
export function row(i: number): Row {
  const series = Math.floor(i / 20), author = `${pick(PEOPLE, Math.floor(series / 5))} ${Math.floor(series / 5) + 1}`;
  const title = `${pick(PLACES, series)}${pick(THINGS, Math.floor(series / 8) + series)} ${series + 1}`;
  return { id: i + 1, folder: `${author}/${title}`, name: `[${author}] ${title} 第${String(i % 20 + 1).padStart(2, "0")}巻.zip` };
}

/** `stamp` gives size and time of each file, so that a scan finds the rows unchanged. */
export function fill(data: string, root: string, books: number, stamp = (i: number) => ({ size: 1_000_000 + i * 7919 % 90_000_000, mtime: 1n })) {
  mkdirSync(data, { recursive: true });
  const db = new DatabaseSync(join(data, "library.db"));
  db.exec("PRAGMA journal_mode = wal; BEGIN");
  db.exec(readFileSync(join(import.meta.dirname, "../../crates/core/src/db/schema.sql"), "utf8"));
  db.exec("PRAGMA user_version = 1");
  db.prepare("INSERT INTO roots (id, path) VALUES (1, ?)").run(root);
  const add = db.prepare(`INSERT INTO books (id, root_id, path, folder, name, sort_key, size, mtime, hash, pages, author, tags, search_text, added_at, last_read_at)
    VALUES (?, 1, ?, ?, ?, ?, ?, ?, randomblob(16), ?, ?, ?, ?, ?, ?)`);
  for (let i = 0; i < books; i++) {
    const { id, folder, name } = row(i), { size, mtime } = stamp(i);
    const author = pick(PEOPLE, Math.floor(i / 100)), tags = `${pick(TAGS, i)}, ${pick(TAGS, Math.floor(i / 20))}`;
    const added = 1_700_000_000_000 + (i * 48_271 % books) * 60_000;
    add.run(id, join(root, folder, name), folder, name, sortKey(name), size, mtime, 150 + i % 100, author, tags,
      normalize([`${folder}/${name}`, author, tags].join("\n")), added, i % 10 ? null : added + 1);
  }
  db.exec("COMMIT");
  db.close();
}
