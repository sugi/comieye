// Collects the licence texts of everything that a package contains: node scripts/licences.js FOLDER
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(import.meta.dirname, ".."), out = process.argv[2];
const triple = `${{ x64: "x86_64", arm64: "aarch64" }[process.arch]}-${{ darwin: "apple-darwin", win32: "pc-windows-msvc" }[process.platform] ?? "unknown-linux-gnu"}`;
const args = ["metadata", "--format-version", "1", "--locked", "--filter-platform", triple];
const meta = JSON.parse(execFileSync("cargo", args, { cwd: root, maxBuffer: 1 << 28, encoding: "utf8" }));
const packages = new Map(meta.packages.map((p) => [p.id, p])), nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));

// Only what ends up in the programs, not what builds or tests them.
const used = new Set(), open = meta.packages.filter((p) => ["comieye", "comieye-core"].includes(p.name)).map((p) => p.id);
while (open.length) {
  const id = open.pop();
  if (used.has(id)) continue;
  used.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) open.push(d.pkg);
}

const mit = readFileSync(join(root, "LICENSE-MIT"), "utf8").replace(/^[^]*?(?=Permission is hereby)/, "");
const parts = [], without = [];
for (const p of [...used].map((id) => packages.get(id)).sort((a, b) => a.name.localeCompare(b.name))) {
  // The licences of comieye itself are copied below.
  if (!p.source) continue;
  const folder = dirname(p.manifest_path);
  // C code that a crate brings along is in a folder below it.
  const files = [".", "vendor"].filter((d) => existsSync(join(folder, d))).flatMap((d) => readdirSync(join(folder, d), { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|patents|authors|unlicense|copyright)/i.test(f.name)).map((f) => join(d, f.name)).sort());
  if (!p.license && !files.length) throw new Error(`${p.name} names no licence`);
  if (!files.length) without.push(p.name);
  const head = `${"=".repeat(80)}\n${p.name} ${p.version}\nLicence: ${p.license ?? "see below"}\n${p.repository ?? ""}\n${p.authors.map((a) => `Author: ${a}\n`).join("")}`;
  // The standard text, because the licence asks for it.
  if (!files.length && /\bMIT\b/.test(p.license)) parts.push(`${head}\n${mit}`);
  else parts.push([head, ...files.map((f) => `--- ${f}\n\n${readFileSync(join(folder, f), "utf8").trim()}\n`)].join("\n"));
}
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "rust-crates.txt"), parts.join("\n"));
for (const f of ["LICENSE-APACHE", "LICENSE-MIT"]) cpSync(join(root, f), join(out, f));
cpSync(join(root, "lib/pdfium-licenses"), join(out, "pdfium"), { recursive: true });
console.log(`${parts.length} crates. Without a licence file of their own: ${without.join(", ") || "none"}`);
